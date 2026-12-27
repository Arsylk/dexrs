#!/usr/bin/env python3
"""The parts of scripts/check.sh that are easier in Python (docs/TESTING.md, "Running").

    preflight [--apk]            the prerequisites, in about a second, before any build
    plan <options>               which test binaries of a nextest step can reuse a recorded pass
    record <options>             the step's result line; records the binaries that passed
    receipt-write / receipt-check  the tree-fingerprint receipt of --skip-if-unchanged

check.sh runs it with `python3 -I`; it uses the standard library only.

The test-result cache (plan, record) keeps, per step, one record per test binary: the SHA-256
of the binary file, the hash of the step's run-time inputs (the files and tools the tests read
that are not compiled into the binary, see `inputs_manifest`), and the hash of the test names
the step selects in it. A binary whose three hashes match a record of a run in which every one
of its selected tests passed is left out of the next run of that step and counted as passed.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import time
import xml.etree.ElementTree as ET
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CACHE_VERSION = 1

DEFAULT_JADX_LIB = "/opt/github/jadx/jadx-cli/build/install/jadx/lib"
DEFAULT_ANDROID_SDK = "/opt/android-sdk"
ANDROID_PLATFORM = "android-37.0"  # dexrs_testkit::classset::ANDROID_PLATFORM
# The jars the tests take from JADX_LIB (crates/dexrs-smali/tests/common, dexrs-decompile's
# common/smali.rs and profile.rs, dexrs-kotlin's kmtext.rs and plan_util.rs, k4_coroutines.rs).
JADX_JARS = [
    "smali-3.0.10.jar",
    "smali-baksmali-3.0.10.jar",
    "smali-dexlib2-3.0.10.jar",
    "smali-util-3.0.10.jar",
    "guava-33.6.0-jre.jar",
    "kotlin-metadata-jvm-2.4.21.jar",
    "kotlin-stdlib-2.4.21.jar",
    "kotlinx-coroutines-core-jvm-1.10.2.jar",
]
JADX_JAR_PREFIXES = ["antlr", "stringtemplate", "jcommander"]
R8_JAR_NAME = "r8-9.5.28.jar"  # crates/dexrs-decompile/tests/profile.rs
# tools/ktcheck SelfTest.findComposeRuntime, and the gradle directories tests read directly.
COMPOSE_RUNTIME = ("androidx.compose.runtime", "runtime-android", "1.7.6")
EXTRA_GRADLE_DIRS = [COMPOSE_RUNTIME, ("androidx.collection", "collection-jvm", "1.4.4")]
DEOBF_SAMPLES = [  # docs/TESTING.md, "Obfuscated samples"
    "AliCrackme_1.apk",
    "com.mistral.jon.classes.dex",
    "CrackMe_OLLVM.apk",
    "gemalto.heavy-obfuscate6.dex",
]
# Paths the tests read outside the repository when they exist (stat fingerprints).
FIXED_EXTERNAL_FILES = [
    "/usr/share/kotlin/lib/kotlin-stdlib.jar",
    "/usr/share/kotlin/lib/kotlinx-coroutines-core-jvm.jar",
    "/usr/share/kotlin/lib/compose-compiler-plugin.jar",
    str(ROOT / "target-shared/k1-base/dexrs"),
    str(ROOT / "target-shared/p4c-base/dexrs"),
]
REFERENCE_JDK = 25  # the JDK the references under fixtures/ref were made with
MIN_JDK = 17  # dexrs_testkit::javacheck::MIN_JDK_FEATURE
WARN_FREE_DISK_GIB = 20
WARN_AVAILABLE_RAM_GIB = 8

# Test binaries whose results are never reused: they read something the inputs hash does not
# cover. Each entry says what.
NOT_CACHED = {
    "dexrs::nav_cli": "builds and runs the Go indexer of /opt/github/dexrs.nvim, another "
    "repository's working tree",
}

# Environment variables the tests, the tools they start, or the step's settings read.
# TMPDIR, PATH (the tools it resolves are hashed instead), RUST_TEST_THREADS and
# NEXTEST_TEST_THREADS (scheduling and pool caps; the timing tests run alone) are left out.
ENV_RE = re.compile(
    r"^(DEXRS_.*|JADX_LIB|GRADLE_CACHE|KOTLIN.*|KTCHECK_.*|JAVACHECK_.*|JAVA_HOME|JAVA"
    r"|_JAVA_OPTIONS|JDK_JAVA_OPTIONS|JAVA_TOOL_OPTIONS|SMALI_.*|R8_JAR|KMDUMP_CP|VERIFY_.*"
    r"|UPDATE_GOLDEN|ANDROID_HOME|ANDROID_SDK_ROOT|HOME|GO[A-Z0-9_]*|RAYON_NUM_THREADS)$"
)


def eprint(*a: object) -> None:
    print(*a, file=sys.stderr, flush=True)


def write_json(path: Path, data: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f"{path.name}.tmp.{os.getpid()}")
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=1, sort_keys=True)
        f.write("\n")
    os.replace(tmp, path)


def read_json(path: Path) -> object:
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_text(text: str) -> str:
    return sha256_bytes(text.encode("utf-8", "surrogateescape"))


class HashMemo:
    """SHA-256 of files, remembered by (size, mtime_ns, inode, ctime_ns) across runs."""

    def __init__(self, path: Path | None) -> None:
        self.path = path
        data = read_json(path) if path else None
        self.memo: dict[str, list] = data if isinstance(data, dict) else {}
        self.used: dict[str, list] = {}

    def _key(self, st: os.stat_result) -> list:
        return [st.st_size, st.st_mtime_ns, st.st_ino, st.st_ctime_ns]

    def _compute(self, path: str) -> str:
        h = hashlib.sha256()
        with open(path, "rb") as f:
            while chunk := f.read(1 << 20):
                h.update(chunk)
        return h.hexdigest()

    def many(self, paths: list[str], member: str | None = None) -> dict[str, str]:
        """SHA-256 of each file (or of `member` inside each zip file); missing files are skipped."""
        out: dict[str, str] = {}
        todo: list[tuple[str, list]] = []
        for p in paths:
            try:
                st = os.stat(p)
            except OSError:
                continue
            key = self._key(st)
            mkey = p if member is None else f"{p}!{member}"
            hit = self.memo.get(mkey)
            if hit and hit[:4] == key:
                out[p] = hit[4]
                self.used[mkey] = hit
            else:
                todo.append((p, key))

        def work(item: tuple[str, list]) -> tuple[str, list, str | None]:
            p, key = item
            try:
                if member is None:
                    return p, key, self._compute(p)
                with zipfile.ZipFile(p) as z:
                    return p, key, sha256_bytes(z.read(member))
            except (OSError, KeyError, zipfile.BadZipFile):
                return p, key, None

        if todo:
            with ThreadPoolExecutor(max_workers=min(8, os.cpu_count() or 2)) as pool:
                for p, key, digest in pool.map(work, todo):
                    if digest is None:
                        continue
                    mkey = p if member is None else f"{p}!{member}"
                    self.memo[mkey] = self.used[mkey] = key + [digest]
                    out[p] = digest
        return out

    def one(self, path: str, member: str | None = None) -> str | None:
        return self.many([path], member).get(path)

    def save(self) -> None:
        # Keep what this run used, plus earlier entries for files that still exist (so the
        # dev and release steps do not evict each other's binaries).
        if not self.path:
            return
        keep = {k: v for k, v in self.memo.items() if k in self.used or os.path.exists(k.split("!")[0])}
        write_json(self.path, keep)


# ---------------------------------------------------------------------------------------------
# Environment shared by preflight and the inputs hash


class Env:
    def __init__(self) -> None:
        e = os.environ
        self.jadx_lib = Path(e.get("JADX_LIB") or DEFAULT_JADX_LIB)
        home = e.get("HOME", "")
        default_gradle = Path(os.path.join(home, ".gradle/caches/modules-2/files-2.1"))
        shared_gradle = ROOT / "target-shared" / "gradle"
        if e.get("GRADLE_CACHE"):
            self.gradle_cache = Path(e["GRADLE_CACHE"])
        elif (default_gradle / COMPOSE_RUNTIME[0]).is_dir() or not shared_gradle.is_dir():
            self.gradle_cache = default_gradle
        else:
            self.gradle_cache = shared_gradle
        self.kotlin_stdlib = Path(e["KOTLIN_STDLIB"]) if e.get("KOTLIN_STDLIB") else None
        self.lib_dir = ROOT / "fixtures" / "build" / "lib"

    def android_jars(self) -> list[Path]:
        roots = [os.environ.get(v) for v in ("ANDROID_HOME", "ANDROID_SDK_ROOT")]
        roots = [r for r in roots if r] + [DEFAULT_ANDROID_SDK]
        return [Path(r) / "platforms" / ANDROID_PLATFORM / "android.jar" for r in roots]


def which(name: str) -> str | None:
    return shutil.which(name)


def realpath(p: str | Path | None) -> str | None:
    return os.path.realpath(p) if p else None


def jdk_tools() -> dict[str, str | None]:
    """java, javac and javap as dexrs_testkit::javacheck::jdk finds them."""
    home = os.environ.get("JAVACHECK_JAVA_HOME")
    if home:
        return {t: str(Path(home) / "bin" / t) if (Path(home) / "bin" / t).is_file() else None for t in ("java", "javac", "javap")}
    return {t: which(t) for t in ("java", "javac", "javap")}


def jdk_home(javac: str | None) -> Path | None:
    if not javac:
        return None
    return Path(os.path.realpath(javac)).parent.parent


def jdk_release(home: Path | None) -> dict[str, str]:
    out: dict[str, str] = {}
    if not home:
        return out
    try:
        for line in (home / "release").read_text(encoding="utf-8", errors="replace").splitlines():
            k, _, v = line.partition("=")
            out[k.strip()] = v.strip().strip('"')
    except OSError:
        pass
    return out


def jdk_feature(version: str) -> int | None:
    parts = re.split(r"[.\-+_]", version)
    try:
        first = int(parts[0])
        return int(parts[1]) if first == 1 else first
    except (ValueError, IndexError):
        return None


def kotlin_home() -> tuple[Path | None, Path | None]:
    """(home, lib/kotlin-compiler.jar) as dexrs_testkit::ktcheck finds them."""
    e = os.environ
    if e.get("KOTLIN_COMPILER_JAR"):
        jar = Path(e["KOTLIN_COMPILER_JAR"])
        return (jar.parent.parent if jar.is_file() else None), (jar if jar.is_file() else None)
    cands = []
    if e.get("KOTLIN_HOME"):
        cands.append(Path(e["KOTLIN_HOME"]))
    k = e.get("KOTLINC") if e.get("KOTLINC") and Path(e["KOTLINC"]).is_file() else which("kotlinc")
    if k:
        cands.append(Path(os.path.realpath(k)).parent.parent)
    cands.append(Path("/usr/share/kotlin"))
    for h in cands:
        if (h / "lib" / "kotlin-compiler.jar").is_file():
            return h, h / "lib" / "kotlin-compiler.jar"
    return None, None


def d8_jar() -> tuple[str | None, Path | None]:
    d8 = which("d8")
    if not d8:
        return None, None
    d = Path(os.path.realpath(d8)).parent
    for cand in (d / "d8.jar", d / "lib" / "d8.jar", d.parent / "framework" / "d8.jar"):
        if cand.is_file():
            return d8, cand
    return d8, None


def r8_jar(env: Env) -> Path:
    return Path(os.environ["R8_JAR"]) if os.environ.get("R8_JAR") else env.jadx_lib / R8_JAR_NAME


def find_in_gradle_cache(d: Path, pred) -> Path | None:
    """dexrs_testkit::ktcheck::find_in_gradle_cache: files one directory below `d`."""
    cands = []
    try:
        subs = list(d.iterdir())
    except OSError:
        return None
    for sub in subs:
        if not sub.is_dir():
            continue
        try:
            for f in sub.iterdir():
                if f.is_file() and pred(f):
                    cands.append(f)
        except OSError:
            continue
    return sorted(cands)[0] if cands else None


def resolve_coord(coord: str, env: Env) -> tuple[Path | None, str | None, str | None]:
    """dexrs_testkit::ktcheck::resolve_kotlin_coord, without extracting: (file, zip member, error).

    A jar resolves to itself; an @aar not yet extracted to fixtures/build/lib resolves to its
    archive and the member classes.jar, whose SHA-256 is the recorded one."""
    spec, _, packaging = coord.partition("@")
    packaging = packaging or "jar"
    parts = spec.split(":")
    if len(parts) != 3 or not all(parts):
        return None, None, f"bad library coordinate {coord}"
    group, artifact, version = parts
    if group == "org.jetbrains.kotlin" and artifact == "kotlin-stdlib":
        ks = env.kotlin_stdlib
        if ks and ks.is_file() and ks.name == f"kotlin-stdlib-{version}.jar":
            return ks, None, None
    d = env.gradle_cache / group / artifact / version
    if packaging == "jar":
        name = f"{artifact}-{version}.jar"
        if (env.jadx_lib / name).is_file():
            return env.jadx_lib / name, None, None
        found = find_in_gradle_cache(d, lambda p: p.name == name)
        if found:
            return found, None, None
        return None, None, f"no jar under {env.jadx_lib} or {d}"
    if packaging == "aar":
        cached = env.lib_dir / f"{artifact}-{version}.jar"
        if cached.is_file():
            return cached, None, None
        aar = find_in_gradle_cache(d, lambda p: p.suffix == ".aar")
        if aar:
            return aar, "classes.jar", None
        return None, None, f"no archive under {d}"
    return None, None, f"packaging {packaging} is not jar or aar"


def classpath_entries(path: Path) -> list[list[str]]:
    out = []
    try:
        lines = path.read_text(encoding="utf-8").splitlines()
    except OSError:
        return out
    for line in lines:
        line = line.strip()
        if line and not line.startswith("#"):
            out.append(line.split())
    return out


def gradle_coordinate_dirs(env: Env) -> list[Path]:
    dirs = set()
    for ref in ROOT.glob("fixtures/ref/*.classpath"):
        for entry in classpath_entries(ref):
            spec = entry[0].partition("@")[0].split(":")
            if len(spec) == 3:
                dirs.add(env.gradle_cache.joinpath(*spec))
    for g in EXTRA_GRADLE_DIRS:
        dirs.add(env.gradle_cache.joinpath(*g))
    return sorted(dirs)


# ---------------------------------------------------------------------------------------------
# preflight


def nextest_required() -> str | None:
    try:
        text = (ROOT / ".config" / "nextest.toml").read_text(encoding="utf-8")
    except OSError:
        return None
    m = re.search(r'nextest-version\s*=\s*\{\s*required\s*=\s*"([^"]+)"', text)
    return m.group(1) if m else None


def version_tuple(v: str) -> tuple[int, ...]:
    return tuple(int(x) for x in re.findall(r"\d+", v)[:3])


def run_text(cmd: list[str], timeout: float = 30) -> str | None:
    try:
        out = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, errors="replace")
    except (OSError, subprocess.SubprocessError):
        return None
    return (out.stdout + out.stderr).strip()


def cmd_preflight(args: argparse.Namespace) -> int:
    started = time.monotonic()
    env = Env()
    memo = HashMemo(Path(args.cache_dir) / "filehash.json" if args.cache_dir else None)
    errors: list[str] = []
    warnings: list[str] = []
    checks = 0

    def need(ok: bool, msg: str) -> bool:
        nonlocal checks
        checks += 1
        if not ok:
            errors.append(msg)
        return ok

    # cargo-nextest, at the version .config/nextest.toml requires.
    required = nextest_required()
    text = run_text(["cargo", "nextest", "--version"])
    m = re.search(r"cargo-nextest (\d+\.\d+\.\d+)", text or "")
    if need(m is not None, "cargo-nextest is not installed (cargo install cargo-nextest --locked); check.sh needs it"):
        if required:
            need(
                version_tuple(m.group(1)) >= version_tuple(required),
                f"cargo-nextest {m.group(1)} is older than the {required} .config/nextest.toml requires",
            )

    # The Kotlin fixture class paths: every coordinate resolves and has its recorded SHA-256.
    recorded: dict[str, set[str]] = {}
    ref_of: dict[str, str] = {}
    for ref in sorted(ROOT.glob("fixtures/ref/*.classpath")):
        for entry in classpath_entries(ref):
            if len(entry) != 2:
                need(False, f"{ref.relative_to(ROOT)}: line '{' '.join(entry)}' is not '<coordinate> <sha256>'")
                continue
            recorded.setdefault(entry[0], set()).add(entry[1])
            ref_of.setdefault(entry[0], ref.name)
    for src in sorted(ROOT.glob("fixtures/src/*/*/classpath")):
        lang, set_name = src.parent.parent.name, src.parent.name
        ref = ROOT / "fixtures" / "ref" / f"{lang}-{set_name}.classpath"
        ref_coords = {e[0] for e in classpath_entries(ref)}
        for entry in classpath_entries(src):
            need(entry[0] in ref_coords, f"{entry[0]} ({src.relative_to(ROOT)}): not recorded in {ref.relative_to(ROOT)}")
    for coord in sorted(recorded):
        path, member, err = resolve_coord(coord, env)
        if not need(path is not None, f"{coord} ({ref_of[coord]}): {err} (JADX_LIB, GRADLE_CACHE, fixtures/build/lib)"):
            continue
        got = memo.one(str(path), member)
        what = f"{path}!{member}" if member else str(path)
        if need(got is not None, f"{coord} ({ref_of[coord]}): cannot read {what}"):
            need(
                got in recorded[coord],
                f"{coord} ({ref_of[coord]}): {what} has SHA-256 {got}, recorded {' or '.join(sorted(recorded[coord]))}",
            )

    # The Compose runtime of ktcheck's self-test (tools/ktcheck SelfTest.findComposeRuntime).
    override = os.environ.get("KTCHECK_COMPOSE_RUNTIME")
    if not (override and Path(override).is_file()):
        d = env.gradle_cache.joinpath(*COMPOSE_RUNTIME)
        aars = sorted([*d.glob("*.aar"), *d.glob("*/*.aar")]) if d.is_dir() else []
        if need(bool(aars), f"ktcheck self-test: no compose runtime .aar under {d} (GRADLE_CACHE or KTCHECK_COMPOSE_RUNTIME)"):
            try:
                with zipfile.ZipFile(aars[0]) as z:
                    need("classes.jar" in z.namelist(), f"ktcheck self-test: {aars[0]} has no classes.jar")
            except (OSError, zipfile.BadZipFile) as e:
                need(False, f"ktcheck self-test: cannot read {aars[0]}: {e}")

    # The jadx distribution's jars and R8.
    smali_override = bool(os.environ.get("SMALI_CP"))
    if need(env.jadx_lib.is_dir(), f"JADX_LIB {env.jadx_lib} is not a directory (the jadx distribution's lib)"):
        for jar in JADX_JARS:
            if smali_override and jar.startswith("smali-"):
                continue
            need((env.jadx_lib / jar).is_file(), f"JADX_LIB: no {jar} in {env.jadx_lib}")
        if not smali_override:
            for prefix in JADX_JAR_PREFIXES:
                need(any(env.jadx_lib.glob(f"{prefix}*.jar")), f"JADX_LIB: no {prefix}*.jar in {env.jadx_lib}")
    need(r8_jar(env).is_file(), f"R8: no {r8_jar(env)} (R8_JAR or JADX_LIB)")

    # d8, the SDK's android.jar, the JDK and kotlinc.
    d8, d8j = d8_jar()
    if need(d8 is not None, "d8: not on PATH (the Android SDK's build-tools)"):
        need(d8j is not None, f"d8: no d8.jar beside {os.path.realpath(d8)}")
    jars = env.android_jars()
    need(any(j.is_file() for j in jars), f"android.jar: no {ANDROID_PLATFORM} android.jar at {' or '.join(map(str, jars))}")
    tools = jdk_tools()
    for t, p in tools.items():
        need(p is not None, f"JDK: no {t} ({'JAVACHECK_JAVA_HOME' if os.environ.get('JAVACHECK_JAVA_HOME') else 'PATH'})")
    if tools["javac"]:
        home = jdk_home(tools["javac"])
        ver = jdk_release(home).get("JAVA_VERSION") or ""
        if not ver:
            out = run_text([tools["javac"], "-version"]) or ""
            ver = out.split()[-1] if out.split() else ""
        feat = jdk_feature(ver)
        if need(feat is not None and feat >= MIN_JDK, f"JDK: {tools['javac']} is version {ver or '?'}; the tests need {MIN_JDK} or newer"):
            need(
                feat == REFERENCE_JDK,
                f"JDK: {home} is JDK {ver}; the references were made with JDK {REFERENCE_JDK} (PATH or JAVACHECK_JAVA_HOME)",
            )
            need((home / "lib" / "ct.sym").is_file(), f"JDK: {home} has no lib/ct.sym (the platform class set needs it)")
    jdk21 = [Path(os.environ["DEXRS_JDK21_HOME"])] if os.environ.get("DEXRS_JDK21_HOME") else sorted(Path("/usr/lib/jvm").glob("java-21*"))
    if not any((p / "bin" / "javac").is_file() for p in jdk21):
        warnings.append("JDK 21: none under /usr/lib/jvm/java-21* (DEXRS_JDK21_HOME); no check.sh test needs it, javacheck's README checks behaviour on it")
    _, kjar = kotlin_home()
    if need(kjar is not None, "kotlinc: no lib/kotlin-compiler.jar under KOTLIN_HOME, kotlinc's home or /usr/share/kotlin"):
        plugin = os.environ.get("KTCHECK_COMPOSE_PLUGIN") or str(kjar.parent / "compose-compiler-plugin.jar")
        need(Path(plugin).is_file(), f"ktcheck self-test: no {plugin} (KTCHECK_COMPOSE_PLUGIN)")
    need(which("go") is not None, "go: not on PATH (tools/refdump, tools/refmodel)")
    need(which("unzip") is not None, "unzip: not on PATH")

    # --apk: the applications and the obfuscated samples.
    if args.apk:
        apks = [p for p in os.environ.get("DEXRS_APKS", "").split(":") if p]
        need(bool(apks), "DEXRS_APKS names no application")
        for p in apks:
            need(Path(p).is_file(), f"DEXRS_APKS: {p} does not exist")
        samples = os.environ.get("DEXRS_DEOBF_SAMPLES", "")
        if need(bool(samples) and Path(samples).is_dir(), f"DEXRS_DEOBF_SAMPLES: {samples or '(unset)'} is not a directory"):
            for name in DEOBF_SAMPLES:
                need((Path(samples) / name).is_file(), f"DEXRS_DEOBF_SAMPLES: no {name} in {samples}")

    # Free disk under the target directory and available memory: warnings only.
    target = Path(args.target_dir or "target")
    probe = target if target.exists() else ROOT
    free = shutil.disk_usage(probe).free / 2**30
    if free < WARN_FREE_DISK_GIB:
        warnings.append(f"disk: {free:.0f} GiB free under {probe} (a cold check.sh --apk writes about 40 GiB)")
    try:
        meminfo = Path("/proc/meminfo").read_text()
        avail = int(re.search(r"MemAvailable:\s+(\d+)", meminfo).group(1)) / 2**20
        if avail < WARN_AVAILABLE_RAM_GIB:
            threads = os.environ.get("NEXTEST_TEST_THREADS") or os.environ.get("RUST_TEST_THREADS") or "8 (config)"
            warnings.append(
                f"memory: {avail:.1f} GiB available; tests run {threads} at once, JVM tests up to 3 at about 1-2.5 GiB each (RUST_TEST_THREADS)"
            )
    except (OSError, AttributeError):
        pass

    memo.save()
    for w in warnings:
        print(f"preflight: warning: {w}")
    for e in errors:
        print(f"preflight: {e}")
    took = time.monotonic() - started
    if errors:
        print(f"== preflight: {len(errors)} of {checks} checks failed ({took:.1f}s); docs/TESTING.md, \"Running\"")
        return 1
    print(f"== preflight: ok ({checks} checks, {len(warnings)} warnings, {took:.1f}s)")
    return 0


# ---------------------------------------------------------------------------------------------
# The inputs hash


def repo_files() -> list[str]:
    out = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        cwd=ROOT, capture_output=True, check=True,
    ).stdout
    return sorted(set(p for p in out.decode("utf-8", "surrogateescape").split("\0") if p))


_TEST_DATA = re.compile(r"^crates/[^/]+/tests/")


RUNTIME_ROOTS = ("fixtures/", "tools/", "assets/", "crates/")
RUNTIME_FILES = (".config/nextest.toml", "scripts/build-fixtures.sh")


def is_runtime_input(path: str) -> bool:
    """Whether a repository file is a run-time input of the tests.

    The tests read, at run time, fixtures/, tools/ (the Java and Go tools they build), assets/
    and their crates' files (tests/data, tests/golden, ...); nextest reads .config/nextest.toml
    (timeouts, test groups). Left out: everything else in the repository (docs/, the README
    files, .github/, check.sh and this script, whose settings are hashed separately), and what
    is compiled into a test binary, whose hash covers it: Rust sources outside tests/data
    (`include!`, `#[path]` modules and `include_str!` read them at build time), the Cargo
    manifests, and Markdown under crates/ outside the tests/ directories."""
    if path in RUNTIME_FILES:
        return True
    if not path.startswith(RUNTIME_ROOTS):
        return False
    name = path.rsplit("/", 1)[-1]
    if path.startswith("crates/"):
        if path.endswith(".rs") and "/tests/data/" not in path:
            return False
        if name == "Cargo.toml" or (path.endswith(".md") and not _TEST_DATA.match(path)):
            return False
    return True


def stat_line(path: str | Path) -> str:
    try:
        st = os.stat(path)
        return f"{st.st_size} {st.st_mtime_ns}"
    except OSError:
        return "missing"


def stat_tree(d: Path, depth: int) -> list[tuple[str, str]]:
    out: list[tuple[str, str]] = []
    if not d.is_dir():
        return [(str(d), "missing")]

    def walk(p: Path, left: int) -> None:
        try:
            entries = sorted(p.iterdir())
        except OSError:
            return
        for e in entries:
            if e.is_dir():
                if left > 0:
                    walk(e, left - 1)
            else:
                out.append((str(e), stat_line(e)))

    walk(d, depth)
    return out


def inputs_manifest(memo: HashMemo, settings: list[str]) -> dict[str, str]:
    """Every run-time input of the tests that is not compiled into a test binary, as
    key -> fingerprint. Repository files by SHA-256; files outside the repository (jars,
    JDKs, SDK, applications) by size and modification time; tools by version."""
    env = Env()
    man: dict[str, str] = {}
    files = [p for p in repo_files() if is_runtime_input(p)]
    links = [p for p in files if os.path.islink(ROOT / p)]
    for p in links:
        man[f"repo:{p}"] = "L " + os.readlink(ROOT / p)
    hashed = memo.many([str(ROOT / p) for p in files if p not in links])
    for p in files:
        if p not in links:
            man[f"repo:{p}"] = hashed.get(str(ROOT / p), "missing")
    for path, st in stat_tree(env.lib_dir, 0):
        man[f"stat:{path}"] = st
    for path, st in stat_tree(env.jadx_lib, 1):
        man[f"stat:{path}"] = st
    for d in gradle_coordinate_dirs(env):
        for path, st in stat_tree(d, 1):
            man[f"stat:{path}"] = st
    extra = [str(j) for j in env.android_jars()] + FIXED_EXTERNAL_FILES + [str(r8_jar(env))]
    tools = jdk_tools()
    home = jdk_home(tools["javac"])
    if home:
        extra.append(str(home / "lib" / "ct.sym"))
        man["jdk:release"] = sha256_text(json.dumps(jdk_release(home), sort_keys=True))
    for t, p in tools.items():
        man[f"tool:{t}"] = f"{realpath(p)} {stat_line(realpath(p)) if p else ''}"
    khome, kjar = kotlin_home()
    man["tool:kotlin"] = f"{khome} {kjar} {stat_line(kjar) if kjar else ''}"
    if khome:
        try:
            man["tool:kotlin-build.txt"] = (khome / "build.txt").read_text().strip()
        except OSError:
            man["tool:kotlin-build.txt"] = "missing"
        extra += [str(khome / "lib" / n) for n in ("kotlin-stdlib.jar", "compose-compiler-plugin.jar")]
    d8, d8j = d8_jar()
    man["tool:d8"] = f"{realpath(d8)} {d8j} {stat_line(d8j) if d8j else ''}"
    for name in ("kotlinc", "go", "unzip", "dexdump"):
        p = which(name)
        man[f"tool:{name}"] = f"{realpath(p)} {stat_line(realpath(p)) if p else ''}"
    man["tool:go-version"] = run_text(["go", "version"]) or "missing"
    man["tool:rustc"] = run_text(["rustc", "-vV"]) or "missing"
    man["tool:nextest"] = run_text(["cargo", "nextest", "--version"]) or "missing"
    for p in [a for a in os.environ.get("DEXRS_APKS", "").split(":") if a]:
        extra.append(p)
    samples = os.environ.get("DEXRS_DEOBF_SAMPLES") or "/opt/github/dex-rs-samples"
    for path, st in stat_tree(Path(samples), 0):
        man[f"stat:{path}"] = st
    for k, v in sorted(os.environ.items()):
        if ENV_RE.match(k):
            man[f"env:{k}"] = v
            for part in v.split(":"):
                if part.startswith("/") and os.path.isfile(part):
                    extra.append(part)
    for p in sorted(set(extra)):
        man[f"stat:{p}"] = stat_line(p)
    for s in settings:
        k, _, v = s.partition("=")
        man[f"setting:{k}"] = v
    return man


def manifest_hash(man: dict[str, str]) -> str:
    return sha256_text("".join(f"{k}\t{v}\n" for k, v in sorted(man.items())))


# ---------------------------------------------------------------------------------------------
# plan / record


def step_slug(step: str) -> str:
    return re.sub(r"[^A-Za-z0-9]+", "_", step).strip("_")


def selected_tests(suite: dict) -> list[str]:
    return sorted(n for n, c in suite.get("testcases", {}).items() if c.get("filter-match", {}).get("status") == "matches")


HASHED_BIN_RE = re.compile(r"^[A-Za-z0-9_.-]+-[0-9a-f]{16}$")


def prune_stale_bins(target_dir: Path, profile_dir: str, live_paths: set[str], min_age_s: float = 3600.0) -> None:
    """Remove unreferenced old hashed test/bin executables from <target_dir>/<profile>/deps.

    Only called on --workspace listings where `live_paths` covers every current workspace
    binary. Leaves `.rlib`/`.rmeta`/`.so`/`.a`, hardlinked binaries (`st_nlink > 1`),
    any live binary, and anything touched within `min_age_s` untouched.
    """
    deps = target_dir / profile_dir / "deps"
    if not deps.is_dir():
        return
    now = time.time()
    live_real = {os.path.realpath(p) for p in live_paths}
    removed, freed = 0, 0
    try:
        entries = list(deps.iterdir())
    except OSError:
        return
    for entry in entries:
        name = entry.name
        if not HASHED_BIN_RE.match(name):
            continue
        try:
            st = entry.lstat()
        except OSError:
            continue
        if not (st.st_mode & 0o111) or entry.is_dir() or entry.is_symlink():
            continue
        if st.st_nlink > 1 or (now - st.st_mtime) < min_age_s:
            continue
        if os.path.realpath(str(entry)) in live_real:
            continue
        try:
            entry.unlink()
            removed += 1
            freed += st.st_size
            dep = entry.with_suffix(".d")
            if dep.is_file():
                dep.unlink()
        except OSError:
            pass
    if removed:
        eprint(f"== pruned {removed} stale binaries ({freed / 1e9:.2f} GB) from {deps}")


def cmd_plan(args: argparse.Namespace) -> int:
    started = time.monotonic()
    cache_dir = Path(args.cache_dir)
    memo = HashMemo(cache_dir / "filehash.json")
    listing = read_json(Path(args.list))
    if not isinstance(listing, dict) or "rust-suites" not in listing:
        eprint(f"check.sh: cannot read the test list {args.list}")
        return 2
    suites: dict = listing["rust-suites"]
    meta = listing.get("rust-build-meta", {})
    target_dir = Path(meta.get("target-directory") or ".")

    missing = [b for b in args.require_binary if b not in suites]
    if missing:
        eprint(f"check.sh: HEAVY_ORACLES names test binaries that do not exist: {', '.join(missing)} (scripts/check.sh)")
        return 2

    man = inputs_manifest(memo, args.setting)
    inputs = manifest_hash(man)
    # The binaries of each package that are not tests (the dexrs CLI, which the dexrs
    # package's tests run through CARGO_BIN_EXE_dexrs) are inputs of that package's tests.
    pkg_extra: dict[str, str] = {}
    for pkg, bins in meta.get("non-test-binaries", {}).items():
        paths = sorted(str(target_dir / b["path"]) for b in bins)
        digests = memo.many(paths)
        pkg_extra[pkg] = sha256_text("".join(f"{p} {digests.get(p, 'missing')}\n" for p in paths))

    selected = {b: selected_tests(s) for b, s in suites.items()}
    run_bins = sorted(b for b, t in selected.items() if t)
    total_selected = sum(len(selected[b]) for b in run_bins)
    skipped = sum(len(s.get("testcases", {})) for s in suites.values()) - total_selected
    if total_selected == 0:
        eprint("check.sh: the step selects no test (nextest would exit 4)")
        return 4
    if args.prune_profile:
        live_paths = {s["binary-path"] for s in suites.values() if s.get("binary-path")}
        for bins in meta.get("non-test-binaries", {}).values():
            for b in bins:
                live_paths.add(str(target_dir / b["path"]))
        prune_stale_bins(target_dir, args.prune_profile, live_paths)

    digests = memo.many([suites[b]["binary-path"] for b in run_bins])
    memo.save()

    cache_path = cache_dir / f"{step_slug(args.step)}.json"
    cache = read_json(cache_path)
    if not isinstance(cache, dict) or cache.get("version") != CACHE_VERSION:
        cache = {"version": CACHE_VERSION, "binaries": {}, "manifest": {}}
    records: dict = cache.get("binaries", {})

    plan_bins = {}
    reused, reused_tests = [], 0
    why = {"never recorded or failed": 0, "binary changed": 0, "inputs changed": 0, "test selection changed": 0, "not cacheable": 0}
    for b in run_bins:
        key = {
            "sha256": digests.get(suites[b]["binary-path"], "missing"),
            "inputs": sha256_text(inputs + "\n" + pkg_extra.get(suites[b].get("package-id", ""), "")),
            "selected": sha256_text("\n".join(selected[b])),
        }
        plan_bins[b] = {"key": key, "tests": len(selected[b])}
        rec = records.get(b)
        if b in NOT_CACHED:
            why["not cacheable"] += 1
        elif not rec or not rec.get("passed"):
            why["never recorded or failed"] += 1
        elif rec.get("sha256") != key["sha256"]:
            why["binary changed"] += 1
        elif rec.get("inputs") != key["inputs"]:
            why["inputs changed"] += 1
        elif rec.get("selected") != key["selected"]:
            why["test selection changed"] += 1
        else:
            reused.append(b)
            reused_tests += len(selected[b])
            plan_bins[b]["reused"] = True
            plan_bins[b]["max_s"] = rec.get("max_s", 0.0)
            plan_bins[b]["max_test"] = rec.get("max_test", "")

    base = args.filter
    if reused:
        excl = " | ".join(f"binary_id(={b})" for b in reused)
        expr = f"({base}) & not ({excl})" if base else f"not ({excl})"
    else:
        expr = base
    Path(args.out_filter).write_text(expr)
    plan = {
        "step": args.step,
        "inputs": inputs,
        "binaries": plan_bins,
        "skipped": skipped,
        "reused_binaries": len(reused),
        "reused_tests": reused_tests,
        "selected_tests": total_selected,
        "cache_path": str(cache_path),
        "manifest": man,
    }
    write_json(Path(args.out_plan), plan)

    took = time.monotonic() - started
    reasons = ", ".join(f"{n} {k}" for k, n in why.items() if n)
    eprint(
        f"== cache ({args.step}): reusing {len(reused)} of {len(run_bins)} binaries ({reused_tests} of "
        f"{total_selected} tests); running {len(run_bins) - len(reused)}{f' ({reasons})' if reasons else ''} ({took:.1f}s)"
    )
    if why["inputs changed"] and cache.get("manifest"):
        old = cache["manifest"]
        changed = sorted(k for k in set(old) | set(man) if old.get(k) != man.get(k))
        shown = ", ".join(changed[:6]) + (f", ... {len(changed) - 6} more" if len(changed) > 6 else "")
        eprint(f"   inputs changed since the last record: {shown}")
    print("run" if len(reused) < len(run_bins) else "skip")
    return 0


def junit_results(path: Path) -> dict[str, dict]:
    """binary id -> {"pass": n, "fail": n, "max_s": t, "max_test": name, "names": set}."""
    out: dict[str, dict] = {}
    try:
        tree = ET.parse(path)
    except (OSError, ET.ParseError):
        return out
    for suite in tree.getroot().iter("testsuite"):
        b = suite.get("name", "")
        r = out.setdefault(b, {"pass": 0, "fail": 0, "max_s": 0.0, "max_test": "", "names": set()})
        for case in suite.iter("testcase"):
            name = case.get("name", "")
            r["names"].add(name)
            failed = any(child.tag in ("failure", "error", "flakyFailure", "rerunFailure") for child in case)
            r["fail" if failed else "pass"] += 1
            try:
                t = float(case.get("time", "0"))
            except ValueError:
                t = 0.0
            if t > r["max_s"]:
                r["max_s"], r["max_test"] = t, name
    return out


def doc_counts(path: str | None) -> tuple[int, int, int, int]:
    """(result lines, passed, failed, skipped) from cargo test's `test result:` lines."""
    if not path or not os.path.exists(path):
        return 0, 0, 0, 0
    n = p = f = s = 0
    text = re.sub(r"\x1b\[[0-9;]*m", "", Path(path).read_text(errors="replace"))
    for line in text.splitlines():
        if line.startswith("test result: "):
            n += 1
            num = lambda w: int(m.group(1)) if (m := re.search(rf"(\d+) {w}", line)) else 0  # noqa: E731
            p += num("passed")
            f += num("failed")
            s += num("ignored") + num("filtered out")
    return n, p, f, s


def cmd_record(args: argparse.Namespace) -> int:
    plan = read_json(Path(args.plan))
    if not isinstance(plan, dict):
        print(f"== result ({args.step}): no test counts reported (the build or the runner failed); {args.runner}, exit {args.rc}")
        return 0
    junit = junit_results(Path(args.junit)) if args.ran else {}
    if args.ran and not junit and args.rc == 0:
        # nextest ran and passed but left no report: the counts would be wrong, so stop.
        print(
            f"== result ({args.step}): no test counts (nextest wrote no JUnit report at {args.junit}); "
            f"{args.runner}, exit {args.rc}"
        )
        eprint(f"check.sh: no JUnit report at {args.junit} after a passing nextest run (.config/nextest.toml, [profile.*.junit])")
        return 2
    cache_path = Path(plan["cache_path"])
    cache = read_json(cache_path)
    if not isinstance(cache, dict) or cache.get("version") != CACHE_VERSION:
        cache = {"version": CACHE_VERSION, "binaries": {}, "manifest": {}}
    records: dict = cache.setdefault("binaries", {})

    passed = failed = 0
    over_budget = []
    now = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    for b, info in plan["binaries"].items():
        if info.get("reused"):
            if args.max_test_seconds and info.get("max_s", 0) > args.max_test_seconds:
                over_budget.append((b, info.get("max_test", ""), info["max_s"]))
            continue
        r = junit.get(b)
        if r is None:
            records.pop(b, None)
            continue
        passed += r["pass"]
        failed += r["fail"]
        if args.max_test_seconds and r["max_s"] > args.max_test_seconds:
            over_budget.append((b, r["max_test"], r["max_s"]))
        complete = r["fail"] == 0 and r["pass"] == info["tests"]
        if complete and b not in NOT_CACHED:
            records[b] = dict(info["key"], passed=True, tests=info["tests"], max_s=r["max_s"], max_test=r["max_test"], at=now)
        else:
            records.pop(b, None)
    expected = plan["selected_tests"] - plan["reused_tests"]
    if args.ran and args.rc == 0 and passed + failed != expected:
        print(
            f"== result ({args.step}): {passed} of {expected} tests in the JUnit report {args.junit}; "
            f"{args.runner}, exit {args.rc}"
        )
        eprint(f"check.sh: nextest passed but its JUnit report has {passed + failed} results for {expected} tests run")
        return 2
    if args.ran and not junit and args.rc != 0:
        print(f"== result ({args.step}): no test counts reported (the build or the runner failed); {args.runner}, exit {args.rc}")
        return 0
    cache["manifest"] = plan["manifest"]
    write_json(cache_path, cache)

    dn, dp, df, ds = doc_counts(args.doc_log)
    passed += plan["reused_tests"] + dp
    failed += df
    skipped = plan["skipped"] + ds
    if args.ran and args.rc != 0 and failed == 0:
        failed_note = " (the runner failed without a failing test)"
    else:
        failed_note = ""
    total_bins = len(plan["binaries"])
    reuse = f"reused {plan['reused_binaries']} of {total_bins} binaries ({plan['reused_tests']} tests) from the cache"
    print(
        f"== result ({args.step}): {passed} passed, {failed} failed{failed_note}, {skipped} skipped; "
        f"{args.runner}, exit {args.rc}; {reuse}"
    )
    if over_budget:
        for b, t, s in over_budget:
            eprint(
                f"check.sh: {b} {t} took {s:.0f}s in this step, over its {args.max_test_seconds:.0f}s budget: "
                "add the binary to HEAVY_ORACLES in scripts/check.sh (or DEXRS_DEV_TEST_BUDGET_S)"
            )
        return 3
    return 0


# ---------------------------------------------------------------------------------------------
# receipts


def cmd_receipt_write(args: argparse.Namespace) -> int:
    data = {
        "tree_hash": args.tree_hash,
        "apk": args.apk,
        "exit": args.exit,
        "elapsed_s": args.elapsed,
        "timestamp": args.timestamp,
        "results": args.result,
    }
    path = Path(args.path)
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f"{path.name}.tmp.{os.getpid()}")
    keys = ["tree_hash", "apk", "exit", "elapsed_s", "timestamp", "results"]
    with open(tmp, "w", encoding="utf-8") as f:
        f.write("{\n" + ",\n".join(f"  {json.dumps(k)}: {json.dumps(data[k], indent=2).replace(chr(10), chr(10) + '  ')}" for k in keys) + "\n}\n")
    os.replace(tmp, path)
    return 0


def cmd_receipt_check(args: argparse.Namespace) -> int:
    data = read_json(Path(args.path))
    if not isinstance(data, dict) or data.get("tree_hash") != args.tree_hash or data.get("exit") != 0:
        return 1
    if args.apk and data.get("apk") != 1:
        return 1
    apk_flag = " --apk" if data.get("apk") == 1 else ""
    print(
        f"== skipped (unchanged tree {args.tree_hash[:12]}; cached{apk_flag} receipt {args.path}, "
        f"{data.get('elapsed_s', '?')}s at {data.get('timestamp', '?')})"
    )
    for line in data.get("results", []):
        print(line)
    print("== ok")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)

    p = sub.add_parser("preflight")
    p.add_argument("--apk", action="store_true")
    p.add_argument("--cache-dir")
    p.add_argument("--target-dir")
    p.set_defaults(func=cmd_preflight)

    p = sub.add_parser("plan")
    p.add_argument("--step", required=True)
    p.add_argument("--list", required=True)
    p.add_argument("--cache-dir", required=True)
    p.add_argument("--filter", default="")
    p.add_argument("--setting", action="append", default=[])
    p.add_argument("--require-binary", action="append", default=[])
    p.add_argument("--out-plan", required=True)
    p.add_argument("--out-filter", required=True)
    p.add_argument("--prune-profile")
    p.set_defaults(func=cmd_plan)

    p = sub.add_parser("record")
    p.add_argument("--step", required=True)
    p.add_argument("--plan", required=True)
    p.add_argument("--junit", required=True)
    p.add_argument("--ran", type=int, required=True)
    p.add_argument("--rc", type=int, required=True)
    p.add_argument("--runner", required=True)
    p.add_argument("--doc-log")
    p.add_argument("--max-test-seconds", type=float, default=0.0)
    p.set_defaults(func=cmd_record)

    p = sub.add_parser("receipt-write")
    p.add_argument("--path", required=True)
    p.add_argument("--tree-hash", required=True)
    p.add_argument("--apk", type=int, required=True)
    p.add_argument("--exit", type=int, required=True)
    p.add_argument("--elapsed", type=int, required=True)
    p.add_argument("--timestamp", required=True)
    p.add_argument("--result", action="append", default=[])
    p.set_defaults(func=cmd_receipt_write)

    p = sub.add_parser("receipt-check")
    p.add_argument("--path", required=True)
    p.add_argument("--tree-hash", required=True)
    p.add_argument("--apk", type=int, required=True)
    p.set_defaults(func=cmd_receipt_check)

    args = ap.parse_args()
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
