#!/usr/bin/env python3
"""prepare_fix.py <unit>

Collects findings for <unit> from every review report in reports/
(review-<any unit>-<lens>.json), assigning each finding to the unit that owns
the file it points at (longest matching path prefix wins). This ensures a bug
spotted during another unit's review is fixed by the crate's actual owner.

Writes reports/findings-<unit>.json and renders briefs/fix-<unit>.md via gen.mjs.
"""
import glob
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO_ROOT = subprocess.check_output(
    ["git", "rev-parse", "--show-toplevel"], cwd=HERE, text=True
).strip().rstrip("/") + "/"
SEV = {"critical": 0, "major": 1, "minor": 2}

# Example Phase 1 ownership table. Longest matching prefix wins (paths relative to repo root).
OWNERS = [
    ("crates/dexrs-insn/tests/", "tooling"),
    ("crates/dexrs-insn/", "insn"),
    ("crates/dexrs-format/", "format"),
    ("crates/dexrs-container/", "container"),
    ("crates/dexrs-testkit/", "tooling"),
    ("crates/dexrs/", "cli"),
    ("tools/", "tooling"),
    ("scripts/", "tooling"),
    ("fixtures/", "tooling"),
]


def owner(path, default):
    rel = path[len(REPO_ROOT):] if path.startswith(REPO_ROOT) else path.lstrip("./")
    best = None
    for prefix, unit in OWNERS:
        if rel.startswith(prefix) and (best is None or len(prefix) > len(best[0])):
            best = (prefix, unit)
    return best[1] if best else default


def main():
    unit = sys.argv[1]
    findings, verdicts, seen = [], [], set()
    for path in sorted(glob.glob(os.path.join(HERE, "reports", "review-*-*.json"))):
        name = os.path.basename(path)[len("review-"):-len(".json")]
        src_unit, lens = name.rsplit("-", 1)
        try:
            with open(path, encoding="utf-8") as fh:
                report = json.load(fh)
        except (OSError, json.JSONDecodeError) as e:
            print(f"skipping unreadable {path}: {e}", file=sys.stderr)
            continue
        if src_unit == unit:
            verdicts.append(f"{lens}: {report.get('verdict', '')}")
        for f in report.get("findings", []):
            if owner(f.get("file", ""), src_unit) != unit:
                continue
            key = (f.get("file"), f.get("line"), (f.get("summary") or "")[:40])
            if key in seen:
                continue
            seen.add(key)
            findings.append(dict(f, from_review=f"{src_unit}/{lens}"))
    findings.sort(key=lambda f: (SEV.get(f.get("severity"), 3), f.get("file", ""), f.get("line", 0)))
    out = os.path.join(HERE, "reports", f"findings-{unit}.json")
    with open(out, "w", encoding="utf-8") as fh:
        json.dump({"unit": unit, "verdicts": verdicts, "findings": findings}, fh, indent=2)
    counts = {s: sum(1 for f in findings if f.get("severity") == s) for s in SEV}
    print(f"{unit}: {len(findings)} findings {counts}; merged into {out}")
    r = subprocess.run(
        ["node", os.path.join(HERE, "gen.mjs"), f"fix-{unit}", out],
        capture_output=True,
        text=True,
    )
    if r.returncode != 0:
        print(r.stderr, file=sys.stderr)
        sys.exit(r.returncode)
    print("brief:", r.stdout.strip().split()[0])


if __name__ == "__main__":
    main()
