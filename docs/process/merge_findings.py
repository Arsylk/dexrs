#!/usr/bin/env python3
"""merge_findings.py <phase-dir> <unit> [<unit> ...]

For each unit, merges reports/review-<unit>-spec.json and
reports/review-<unit>-robust.json into reports/findings-<unit>.json:
findings deduplicated by (file, line, first 40 chars of summary), ordered by
severity, plus both verdicts. Prints a one-line summary per unit.
"""
import json
import os
import sys

SEV = {"critical": 0, "major": 1, "minor": 2}


def main():
    phase = sys.argv[1]
    for unit in sys.argv[2:]:
        merged, verdicts, seen = [], [], set()
        for lens in ("spec", "robust"):
            p = os.path.join(phase, "reports", f"review-{unit}-{lens}.json")
            if not os.path.exists(p):
                print(f"{unit}: missing {p}", file=sys.stderr)
                continue
            with open(p, encoding="utf-8") as fh:
                r = json.load(fh)
            verdicts.append(f"{lens}: {r.get('verdict', '')}")
            for f in r.get("findings", []):
                key = (f.get("file"), f.get("line"), (f.get("summary") or "")[:40])
                if key in seen:
                    continue
                seen.add(key)
                f["lens"] = lens
                merged.append(f)
        merged.sort(key=lambda f: (SEV.get(f.get("severity"), 3), f.get("file", ""), f.get("line", 0)))
        out = os.path.join(phase, "reports", f"findings-{unit}.json")
        with open(out, "w", encoding="utf-8") as fh:
            json.dump({"unit": unit, "findings": merged, "verdicts": verdicts}, fh, indent=2)
        counts = {s: sum(1 for f in merged if f.get("severity") == s) for s in SEV}
        print(f"{unit}: {len(merged)} findings {counts} -> {out}")


if __name__ == "__main__":
    main()
