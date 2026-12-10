#!/usr/bin/env python3
"""How closely a run's answers follow a reference run's (spec 0017, stage 2): the share
of tokens identical to the reference, position by position, per prompt and overall,
for each number of streams. The bar asks for at least 95 %.

    python3 compare.py ref.json lab.json
"""

import json
import sys
from pathlib import Path


def agreement(ref: list, got: list) -> tuple[int, int]:
    """Tokens equal at the same position, out of the longer answer's length."""
    same = sum(1 for a, b in zip(ref, got) if a == b)
    return same, max(len(ref), len(got))


def compare(reference: dict, run: dict) -> dict:
    ref = {a["id"]: a["tokens"] for a in reference["runs"][0]["answers"]}
    out = []
    for r in run["runs"]:
        same = total = 0
        worst = []
        for a in r["answers"]:
            s, t = agreement(ref.get(a["id"], []), a["tokens"])
            same, total = same + s, total + t
            worst.append((s / t if t else 1.0, a["id"]))
        worst.sort()
        out.append({"streams": r["streams"], "share": same / total if total else 1.0,
                    "worst": worst[:3]})
    return {"runs": out, "meets_bar": all(r["share"] >= 0.95 for r in out)}


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    reference, run = (json.loads(Path(p).read_text()) for p in argv)
    c = compare(reference, run)
    for r in c["runs"]:
        worst = ", ".join(f"{i} {s:.0%}" for s, i in r["worst"])
        print(f"{r['streams']:2d} streams: {r['share']:.1%} of tokens as the reference (lowest: {worst})")
    print("meets the 95 % bar" if c["meets_bar"] else "BELOW the 95 % bar")
    return 0 if c["meets_bar"] else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
