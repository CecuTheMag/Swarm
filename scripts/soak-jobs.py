#!/usr/bin/env python3
"""The jobs of the soak test (spec 0026), one JSON file each, into DIR:

    python3 scripts/soak-jobs.py DIR [--mbpp mbpp.jsonl] [--sw-data SWDIR] [--model ID]

π (with its exact answer), a small render, a neural sweep, a sequence search (needs
`sh scripts/sw-dataset.sh SWDIR` first), Python tests of MBPP's own solutions (with the
number solved), code by the model (with --model) and a timetable. The π answer and the
timetable come from `cargo run --release` (kernels' pi-expect, timetable's school-job).
"""

import argparse
import json
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def cargo_example(package, example, *args):
    out = subprocess.run(
        ["cargo", "run", "-q", "--release", "-p", package, "--example", example, "--", *map(str, args)],
        cwd=ROOT, capture_output=True, text=True, check=True,
    )
    return json.loads(out.stdout)


def fasta(path):
    records, name, seq = [], None, []
    for line in open(path, encoding="utf-8"):
        line = line.strip()
        if line.startswith(">"):
            if name:
                records.append((name, "".join(seq)))
            name, seq = line[1:].split()[0], []
        elif line:
            seq.append(line)
    if name:
        records.append((name, "".join(seq)))
    return records


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("dir")
    p.add_argument("--mbpp", help="MBPP's mbpp.jsonl")
    p.add_argument("--sw-data", help="the folder scripts/sw-dataset.sh filled")
    p.add_argument("--model", help="a model of templates/code/catalog.json, for the code job")
    a = p.parse_args()
    os.makedirs(a.dir, exist_ok=True)

    def write(name, job, expect=None):
        json.dump(job, open(os.path.join(a.dir, f"{name}.json"), "w", encoding="utf-8"), ensure_ascii=False)
        if expect is not None:
            json.dump(expect, open(os.path.join(a.dir, f"{name}.expect.json"), "w"))
        print(f"{name}: {job['template']}{' (with its answer)' if expect else ''}")

    units, samples, seed = 64, 1 << 24, 2026
    write("1-pi", {"template": "pi", "params": {"units": units, "samples_per_unit": samples, "seed": seed}},
          cargo_example("kernels", "pi-expect", units, samples, seed))
    write("2-render", {"template": "pt", "params": {"width": 640, "height": 384, "tile": 64, "spp": 32,
                                                     "passes": 2, "seed": 7}})
    write("3-sweep", {"template": "nn", "params": {"dataset": "glyphs", "steps": 200, "hidden": [8, 16, 32],
                                                    "layers": [1, 2], "learning_rate": [0.05, 0.3], "batch": [16],
                                                    "seeds": 2, "seed": 9}})
    if a.sw_data:
        queries = [{"name": n, "sequence": s} for n, s in fasta(os.path.join(a.sw_data, "bsubtilis-queries.fasta"))]
        database = open(os.path.join(a.sw_data, "ecoli.fasta"), encoding="utf-8").read()
        write("4-search", {"template": "sw", "params": {"alphabet": "protein", "queries": queries,
                                                        "database": database, "top": 10}})
    else:
        print("4-search: skipped (no --sw-data)", file=sys.stderr)
    if a.mbpp:
        problems = [json.loads(line) for line in open(a.mbpp, encoding="utf-8")]
        problems = [q for q in problems if 11 <= q["task_id"] <= 510]

        def tests(setup, asserts, first):
            return "\n".join(
                f"def test_{first + i}():\n" + "\n".join("    " + l for l in (setup.strip() + "\n" + t.strip()).strip().splitlines()) + "\n"
                for i, t in enumerate(asserts))

        # MBPP's own solutions that pass their tests (all but three, measured): solved = all.
        chosen = [q for q in problems if q["task_id"] not in (MBPP_FAILING)][:20]
        tasks = [{"id": f"mbpp-{q['task_id']}", "solution": q["code"].replace("\r\n", "\n") + "\n",
                  "tests": tests(q.get("test_setup_code") or "", q["test_list"] + (q.get("challenge_test_list") or []), 1)}
                 for q in chosen]
        write("5-python-tests", {"template": "pytest", "params": {"tasks": tasks}}, {"solved": len(tasks)})
        if a.model:
            code = [{"id": f"mbpp-{q['task_id']}", "statement": q["text"],
                     "visible": tests(q.get("test_setup_code") or "", q["test_list"][:1], 1),
                     "hidden": tests(q.get("test_setup_code") or "", q["test_list"][1:], 2)}
                    for q in problems[20:25]]
            write("6-code", {"template": "code", "params": {"model": a.model, "tasks": code, "rounds": 2}})
    else:
        print("5-python-tests, 6-code: skipped (no --mbpp)", file=sys.stderr)
    write("7-timetable", cargo_example("timetable", "school-job", 40, 8, 500_000))


# The task ids whose reference solution fails its own tests in the sandbox.
MBPP_FAILING = (19, 46, 123)

if __name__ == "__main__":
    main()
