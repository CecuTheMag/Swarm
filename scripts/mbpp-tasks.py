#!/usr/bin/env python3
"""MBPP as a job of the coding agent (spec 0025, phase 4).

MBPP (Mostly Basic Python Problems, Austin et al. 2021, CC BY 4.0): its 500 test
problems (task ids 11 to 510). Each becomes a task whose statement is MBPP's text, whose
visible test is its first assert and whose hidden tests are the rest (and the challenge
tests, when there are any). MBPP's setup code goes before every test.

    curl -fsSL -o mbpp.jsonl https://raw.githubusercontent.com/google-research/google-research/master/mbpp/mbpp.jsonl
    python3 scripts/mbpp-tasks.py mbpp.jsonl code MODEL > code-job.json
    python3 scripts/mbpp-tasks.py mbpp.jsonl reference > reference-job.json

`code` prints a `code` job for MODEL; `reference` prints a `pytest` job of MBPP's own
solutions against the same tests, to check the harness.
"""

import json
import sys


def tests(setup, asserts, first):
    """`test_N` functions, one per assert, numbered from `first`."""
    out = []
    for i, a in enumerate(asserts):
        body = "\n".join("    " + line for line in (setup.strip() + "\n" + a.strip()).strip().splitlines())
        out.append(f"def test_{first + i}():\n{body}\n")
    return "\n".join(out)


def main():
    if len(sys.argv) < 3 or sys.argv[2] not in ("code", "reference"):
        sys.exit(__doc__)
    problems = [json.loads(line) for line in open(sys.argv[1], encoding="utf-8")]
    problems = [p for p in problems if 11 <= p["task_id"] <= 510]
    assert len(problems) == 500, len(problems)
    tasks = []
    for p in problems:
        setup = p.get("test_setup_code", "") or ""
        asserts = p["test_list"] + (p.get("challenge_test_list") or [])
        visible = tests(setup, asserts[:1], 1)
        hidden = tests(setup, asserts[1:], 2)
        tid = f"mbpp-{p['task_id']}"
        if sys.argv[2] == "code":
            tasks.append({"id": tid, "statement": p["text"], "visible": visible, "hidden": hidden})
        else:
            tasks.append({"id": tid, "solution": p["code"].replace("\r\n", "\n") + "\n",
                          "tests": visible + "\n" + hidden})
    if sys.argv[2] == "code":
        if len(sys.argv) < 4:
            sys.exit("code needs the model's id")
        job = {"template": "code", "params": {"model": sys.argv[3], "tasks": tasks}}
    else:
        job = {"template": "pytest", "params": {"tasks": tasks}}
    json.dump(job, sys.stdout, ensure_ascii=False)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
