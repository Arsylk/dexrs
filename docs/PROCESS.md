# How `dexrs` was built: multi-agent engineering process, wins, and losses

`dexrs` reached 616,662 lines of Rust across 21 crates in 36 days (2026-11-03 to 2026-12-09, 61 commits on `master`), built through multi-agent orchestration across Claude Code, Antigravity, and OpenCode.

Most descriptions of agent-built software skip the mechanics that actually keep a large compiler codebase from decaying into plausible-looking nonsense. This document records the process we used, how agents communicated across isolated runs and different harnesses, the reusable scripts and JSON schemas extracted from our local `.orchestration/` workspace ([`docs/process/`](process/README.md)), and an honest account of what worked and what did not.

## 1. The core premise: contracts and oracles over prompts

Prompt wording mattered far less than two structural constraints:

1. **Written contracts before code.** Every major subsystem started as a short, concrete contract under `docs/` (`ARCHITECTURE.md`, `MODEL.md`, `IR.md`, `TYPES.md`, `STRUCTURE.md`, `DECOMPILE.md`, `PLUGINS.md`, `DEOBF.md`, `KOTLIN.md`, `VERIFY.md`). Before writing Rust for a phase, independent review agents attacked the design spec for architectural seams and soundness gaps across two to three revision rounds.
2. **Independent differential oracles.** We never trusted an implementer agent's self-report that its code was right. Every layer had an external or independent ground truth:
   - `dexdump -d` across fixtures and 7.0M real-APK instructions (`dexrs-format`, `dexrs-insn`)
   - `baksmali` / `smali` round-trip (`dexrs-smali`)
   - `javap` declarations (`dexrs-classfile`)
   - `kotlin-metadata-jvm` JSON oracle (`dexrs-kotlin`)
   - `javac` and `kotlinc 2.4.21` recompilation + JVM execution equivalence (`dexrs-decompile`)
   - `--no-default-features` plugin neutrality and 1-vs-16 thread byte-identity (`scripts/check.sh`)
   - Independent AST-to-SSA re-lowering and simulation equivalence (`dexrs-verify`, `V1` and `V2`), itself audited by 1,886 AST semantic mutation tests

When an agent had to satisfy `dexdump`, `kotlinc`, JVM execution equivalence, and an independent re-lowering verifier at the same time, shortcuts failed loudly instead of hiding in readable pseudocode.

## 2. The orchestration loop

Phases 1 through 4 and the plugin stages (`P1-P5`, `R1`, `N1`, `K0-K4`, `V1`) ran as structured waves coordinated by small Node and Python scripts (`gen.mjs`, `merge_findings.py`, `prepare_fix.py`, open-sourced in sanitized form under [`docs/process/`](process/README.md)). Over 36 days those waves produced 469 structured JSON reports.

```text
1. Design round & spec review
   docs/*.md drafted -> independent arch + exactness critiques -> contracts frozen
        |
        v
2. Disjoint unit briefs (gen.mjs + prompts.mjs)
   Each parallel unit gets strict file ownership, its own CARGO_TARGET_DIR,
   and an explicit JSON output schema (IMPL_SCHEMA).
        |
        v
3. Implementation + API handoff
   Implementer writes code + tests, runs fmt/clippy/test/doc,
   and emits <unit>.json + <unit>-api.md (public seam doc for downstream units).
        |
        v
4. Dual blind review (never sees implementer chat)
   - review-<unit>-spec.json   (contract & exactness compliance)
   - review-<unit>-robust.json (panics, hostile input, fuel budgets, edge cases)
   Every finding requires a concrete failure_scenario (FINDINGS_SCHEMA).
        |
        v
5. Cross-unit finding routing (prepare_fix.py)
   Routes every finding to the unit that owns the file (not necessarily the
   unit whose review spotted it), deduplicates by (file, line, summary),
   and renders fix-<unit>.md.
        |
        v
6. Fixer pass (FIX_SCHEMA)
   Fixes valid findings and must justify every rejected finding explicitly.
        |
        v
7. Stage gate (GATE_SCHEMA + scripts/check.sh --apk)
   Runs full fmt, clippy -D warnings, rustdoc -D warnings, plugin neutrality,
   dev + release oracle suites, real-APK tests, Java byte-identity vs base,
   and 1-vs-16 thread determinism. Only the orchestrator commits.
```

### Key rules that prevented chaos

- **Strict file ownership.** Parallel agents never edited the same crate or root `Cargo.toml`. If an agent needed a change outside its owned paths, it wrote the request into `notes` in its JSON report instead of editing across boundaries.
- **Per-agent build isolation.** Concurrent agents prefixed every Cargo invocation with `CARGO_TARGET_DIR=target-<unit>` so builds did not stall on a shared lock, while heavy full-workspace gates serialized under `flock`.
- **No git writes by workers.** Implementation, review, and fix agents were forbidden from running `git add`, `git commit`, `git checkout`, or `git reset`. The orchestrator merged worktrees and committed only after the stage gate passed.
- **Explicit API handoff artifacts (`<unit>-api.md`).** When parallel units depended on an upstream crate (for example, `k4p` adding 9 additive AST variants in `dexrs-ast` while `k4f` worked in parallel on `dexrs-kotlin/src/coroutines/`), the upstream unit published `<unit>-api.md` documenting exact signatures and invariants first.
- **Mandatory failure scenarios in reviews.** Reviewers could not file vague complaints ("this looks fragile"). `FINDINGS_SCHEMA` required `file`, `line`, `severity`, `failure_scenario` (a concrete input or state producing a wrong result, panic, or spec violation), and `fix_hint`.

## 3. Cross-harness handoffs without shared chat memory

Work on `dexrs` moved across three different agent harnesses over the 5 weeks:
- **Claude Code** (`claude-opus-5-5` + routed `gemini-4-neon`): Phases 0-4 orchestrated waves (`K0-K4`, `V1`, `P1-P5`, `R1`, `N1`, Wave 3 fallback reduction).
- **Antigravity** (`gemini-4-neon`, `claude-opus-5-5-high`): late Phase 4 integration, `E1` error-rate work, and debugging sessions.
- **OpenCode** (`gemini-4-neon`, `gpt-6.2-sol`): `E1` completion, `R2` readability passes, `V2` Kotlin re-lowering verifier, `K5` phase gate, and public release prep.

Switching harnesses worked because **no critical state lived inside a chat transcript**. Every standing invariant, open refusal bucket, and acceptance target lived in versioned `docs/*.md` files, git history, `scripts/check.sh`, and short handoff notes pointing to exact commit SHAs and failing test names. A fresh agent in a different tool could pick up `V2` or `R2` cold and immediately run the exact same gate.

## 4. What worked (concrete wins)

- **Dual blind review caught subtle soundness bugs that compilers missed.** In Wave 3 (`k4p`), the implementer pushed Kotlin fixture recompilation to 81.9% d8 / 78.4% R8. A blind review (`docs/process/examples/review-k4p-criticals.json`) caught 3 critical and 8 major soundness defects:
  1. Inserting `!!` on non-dereference arguments and returns (which reordered side effects and threw spurious NPEs where DEX `check-cast` passes `null`).
  2. Printing `as MutableList<...>` on read-only Kotlin collections (`emptyList()`), causing runtime `ClassCastException` via `TypeIntrinsics.asMutableList` (verified live with `kotlinc` + `java`).
  3. Missing Kotlin's `*` spread operator on `Arrays.copyOf(...)` in `String.format`, causing 172 behavioral diffs in `kotlin_execution_equivalence` (which the implementer had missed by running only `kotlin_exec_coroutines`).
  Fixing those bugs cost 29 d8 / 11 R8 recompiled methods (81.9% -> 76.3% d8, 78.4% -> 76.1% R8) and 458 production coroutine machines in `k4f` (51.39% -> 47.29%), but kept execution equivalence at 0 diffs.
- **The re-lowering verifier paid for itself immediately.** Implementing `V2` exposed two real nullability bugs in `dexrs-kotlin` (`expr_may_be_nullable_for_deref` and `strip_redundant_casts`) that compiled cleanly under `kotlinc` and would have silently altered runtime null behavior. Running `V2` on a real 151 MB multi-DEX APK also immediately exposed a cross-DEX `FieldId`/`MethodId` resolution bug in `V2` itself (`2,252` false `coroutine-deleted-role` rejections dropped to `0`).
- **Blind pre-release audits caught high-impact non-code errors.** A blind confirmation review of the public release tree caught 8 corrupted sections in `LICENSE` (96.36% text similarity to Apache-2.0, below GitHub Licensee's 98% detection threshold, which had caused GitHub to report `Other` instead of `Apache-2.0`). A final fact-check on our release announcement also caught a false implication that `dexrs` decoded binary `AndroidManifest.xml` (only listed as a non-goal in `ARCHITECTURE.md`) and corrected an imprecise coroutine fallback breakdown.
- **Fuel budgets eliminated parallel nondeterminism.** Replacing wall-clock timeouts with deterministic `dexrs_ir::Fuel` work counters kept 1-vs-16 thread exports byte-identical across 192 fixtures and both real production APKs.

## 5. What failed, hurt, or cost more than expected (honest losses)

- **Real-world R8 coroutines were far harder than synthetic fixtures.** `K4` inverted 97.8% (88/90) of synthetic fixture state machines, but landed at only **15.07%** on our 151 MB R8-obfuscated production APK because R8 outlined nested lambdas into static forwarders and renamed `kotlinx.coroutines` builders. A full follow-up Wave 3 stage lifted that to **47.29%** (`5,291 / 11,187`), still short of the original 80% stretch goal. Keeping the rule "exact or fall back" meant accepting 47.29% with 0 raw state machines leaked into `.kt` rather than printing broken Kotlin.
- **Synthetic Compose fixtures hid Compose 1.8+.** `K3` hit 100% canonical acceptance on Compose 1.7.6 fixtures (`clean-compose.dex`), while real production APKs compiled with Compose 1.8+ emitted inlined `@Composable inline` `Composer` calls and strong-skipping `$dirty` phis that triggered fallbacks on ~85% of restart groups. Rather than weakening verifier soundness late in Phase 4, we measured the impact (1.8%-3.8% of coroutine machines) and deferred Compose 1.8+ cleanly past v0.1.
- **Build, disk, and JVM tooling friction.** Parallel Rust builds plus dev/release/apk test profiles routinely grew target directories to 60 GB; exporting 90k files from a 151 MB APK filled `/tmp` tmpfs (`ENOSPC`); parallel JVM test pools hit Linux `/tmp/hsperfdata_*` PID-lock warnings on stdout; and running full `scripts/check.sh --apk` gates initially took 60-100 minutes until we added a per-binary test-result cache in `scripts/check_helper.py` and split heavy whole-corpus oracles into `release-test`.
- **Compute and token cost.** From local session telemetry (`~/.local/share/opencode/opencode.db`, `~/.gemini/antigravity-cli/conversations/*.db`, and preserved `~/.claude/projects/` logs from 2026-11-23 onward, extrapolated across the pruned first 20 days by Rust LOC written and `.orchestration/` report count), the full 36-day run to v0.1.0 consumed an estimated **6B-9B total tokens** (over 95% prompt-cache reads), corresponding to roughly **$4,800-$5,800 in retail API-equivalent value** (~$0.008-$0.009 per line of Rust), though actual out-of-pocket under flat-rate subscriptions was roughly an order of magnitude lower (~$300-$600).
- **Internal path and artifact drift.** Keeping `.orchestration/` gitignored avoided committing 39 MB of raw scratch CSVs, logs, and backup files, but local paths (`/home/<user>/...`, `/opt/...`) still crept into ignored real-APK tests, helper scripts, and `docs/ROADMAP.md` citations, requiring a dedicated scrub before making the repository public.

## 6. Why raw `.orchestration/` is not committed (and what is)

The local `.orchestration/` folder totals 39 MB across ~1,100 files, nearly half of which is scratch exports, `.csv` surveys, `.log` dumps, `.gz` method lists, and `.bak-*` backups, with hundreds of machine-specific paths. Rather than bloating `git clone` with raw scratch output, we extracted the reusable core into [`docs/process/`](process/README.md):

- `docs/process/gen.mjs`: brief generator wiring prior JSON reports and output schemas into per-unit briefs.
- `docs/process/merge_findings.py`: merges dual blind reviews (`spec` + `robust`), deduplicating and sorting by severity.
- `docs/process/prepare_fix.py`: routes review findings across units by longest-prefix file ownership before generating fix briefs.
- `docs/process/schemas.json`: the four JSON schemas (`IMPL_SCHEMA`, `FINDINGS_SCHEMA`, `FIX_SCHEMA`, `GATE_SCHEMA`) used for agent-to-agent handoffs.
- `docs/process/examples/review-k4p-criticals.json`: a real sanitized excerpt of three critical soundness bugs caught by blind review.
