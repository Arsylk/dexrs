# Orchestration Process Templates (`docs/process/`)

Sanitized, reusable versions of the scripts and schemas used to coordinate parallel implementation, dual blind review, cross-unit fix routing, and stage gates while building `dexrs` (see [`docs/PROCESS.md`](../PROCESS.md)).

## Files

- [`gen.mjs`](gen.mjs): renders per-unit Markdown briefs from a `prompts.mjs` module, prior JSON reports, and required output schemas.
- [`merge_findings.py`](merge_findings.py): merges `review-<unit>-spec.json` and `review-<unit>-robust.json` into a deduplicated, severity-sorted `findings-<unit>.json`.
- [`prepare_fix.py`](prepare_fix.py): collects findings across *all* review reports and routes each finding to the unit that owns its file path (longest prefix wins), then renders `briefs/fix-<unit>.md`.
- [`schemas.json`](schemas.json): the four JSON schemas (`IMPL_SCHEMA`, `FINDINGS_SCHEMA`, `FIX_SCHEMA`, `GATE_SCHEMA`) enforced on agent reports.
- [`examples/review-k4p-criticals.json`](examples/review-k4p-criticals.json): a real sanitized excerpt from the Wave 3 blind review of `k4p` showing three critical soundness defects caught before merge.

## Typical wave sequence

```bash
# 1. Generate disjoint unit briefs
node gen.mjs format-core
node gen.mjs insn

# 2. After implementers write reports/<unit>.json and <unit>-api.md, generate blind reviews
node gen.mjs review-format-spec
node gen.mjs review-format-robust

# 3. Route findings across all reviews to the owning unit and render fix briefs
python3 prepare_fix.py format

# 4. After fixers write reports/fix-<unit>.json, generate and run the stage gate
node gen.mjs gate-1
```
