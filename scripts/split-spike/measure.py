#!/usr/bin/env python3
"""Measures a model served by llama-server (spec 0017, stage 2): the fixed prompts of
prompts.json, greedy, at several numbers of streams at once, with tokens per second and
every answer's tokens, into a JSON file for compare.py.

    python3 measure.py --server http://HEAD:8080 --label lab --out lab.json
    python3 measure.py --server http://HEAD:8080 --until-recovered --reference ref.json

The server must have as many slots as the most streams asked (-np 16). Uses only the
standard library.
"""

import argparse
import http.client
import json
import sys
import time
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).parent


def post(server: str, path: str, body: dict, timeout: float) -> dict:
    req = urllib.request.Request(server.rstrip("/") + path, data=json.dumps(body).encode(),
                                 headers={"content-type": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read())


def ask(server: str, prompt: dict, n_predict: int, timeout: float, suffix: str) -> dict:
    """One prompt: the model's chat template applied by the server, then greedy decoding
    with a fixed seed, returning the tokens as well as the text."""
    messages = []
    if prompt.get("system"):
        messages.append({"role": "system", "content": prompt["system"]})
    messages.append({"role": "user", "content": prompt["user"] + suffix})
    text = post(server, "/apply-template", {"messages": messages}, timeout)["prompt"]
    started = time.monotonic()
    r = post(server, "/completion", {
        "prompt": text, "n_predict": n_predict, "temperature": 0, "top_k": 1, "seed": 1,
        "cache_prompt": False, "return_tokens": True,
    }, timeout)
    t = r.get("timings", {})
    return {
        "id": prompt["id"], "tokens": r.get("tokens", []), "text": r.get("content", ""),
        "predicted_n": t.get("predicted_n", len(r.get("tokens", []))),
        "predicted_per_second": t.get("predicted_per_second"),
        "seconds": time.monotonic() - started,
    }


def ask_again_if_dropped(server: str, prompt: dict, n_predict: int, timeout: float,
                         suffix: str, tries: int = 4) -> dict:
    """`ask`, again when the connection was dropped before any answer: many streams
    connecting at once can overflow the server's listen backlog (llama-server's HTTP
    library keeps 5), and the request then never reached the model. Greedy decoding makes
    the answer the same; the wait counts in the wall time."""
    for attempt in range(tries):
        try:
            return ask(server, prompt, n_predict, timeout, suffix)
        except (ConnectionResetError, http.client.RemoteDisconnected):
            if attempt == tries - 1:
                raise
            time.sleep(0.2 * (attempt + 1))
    raise AssertionError("unreachable")


def run(server: str, prompts: list, streams: int, n_predict: int, timeout: float, suffix: str) -> dict:
    """Every prompt once, `streams` at a time; the total rate counts all tokens over the
    wall time."""
    started = time.monotonic()
    with ThreadPoolExecutor(max_workers=streams) as pool:
        answers = list(pool.map(
            lambda p: ask_again_if_dropped(server, p, n_predict, timeout, suffix), prompts))
    wall = time.monotonic() - started
    tokens = sum(a["predicted_n"] for a in answers)
    return {"streams": streams, "wall_seconds": wall, "tokens": tokens,
            "tokens_per_second": tokens / wall if wall > 0 else 0.0, "answers": answers}


def until_recovered(server: str, prompts: list, reference: dict, n_predict: int,
                    timeout: float, suffix: str, give_up: float) -> dict:
    """For the fault test: asks the first prompt every 2 s; from the first failure (a PC
    was powered off) to the first answer again is the recovery. The answer must be the
    reference's."""
    ref = {a["id"]: a["tokens"] for a in reference["runs"][0]["answers"]}
    failed_at = None
    deadline = time.monotonic() + give_up
    while time.monotonic() < deadline:
        try:
            a = ask(server, prompts[0], n_predict, timeout, suffix)
            if failed_at is not None:
                return {"recovered": True, "recovery_seconds": time.monotonic() - failed_at,
                        "same_as_reference": a["tokens"] == ref.get(a["id"])}
        except (urllib.error.URLError, TimeoutError, ConnectionError, OSError) as e:
            if isinstance(e, urllib.error.HTTPError):
                e.close()
            if failed_at is None:
                failed_at = time.monotonic()
                print(f"failure seen ({e}); waiting for the head to come back", file=sys.stderr)
        time.sleep(2)
    return {"recovered": False, "recovery_seconds": None, "same_as_reference": None}


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--server", required=True, help="llama-server's address, e.g. http://10.0.0.5:8080")
    ap.add_argument("--label", default="run", help="what this run is: reference, lab, …")
    ap.add_argument("--out", type=Path, help="where to write the results (JSON)")
    ap.add_argument("--streams", default="1,4,16", help="numbers of streams at once")
    ap.add_argument("--n-predict", type=int, default=128)
    ap.add_argument("--timeout", type=float, default=900)
    ap.add_argument("--suffix", default="", help="appended to every prompt, e.g. ' /no_think' for Qwen3")
    ap.add_argument("--prompts", type=Path, default=HERE / "prompts.json")
    ap.add_argument("--until-recovered", action="store_true", help="the fault test")
    ap.add_argument("--reference", type=Path, help="the reference run, for the fault test")
    ap.add_argument("--give-up", type=float, default=600)
    a = ap.parse_args(argv)
    prompts = json.loads(a.prompts.read_text())
    if a.until_recovered:
        if not a.reference:
            ap.error("--until-recovered needs --reference")
        r = until_recovered(a.server, prompts, json.loads(a.reference.read_text()),
                            a.n_predict, a.timeout, a.suffix, a.give_up)
        print(json.dumps(r, indent=2))
        return 0 if r["recovered"] and r["same_as_reference"] else 1
    runs = []
    for s in (int(x) for x in a.streams.split(",")):
        r = run(a.server, prompts, s, a.n_predict, a.timeout, a.suffix)
        print(f"{a.label}: {s:2d} streams  {r['tokens']:5d} tokens in {r['wall_seconds']:7.1f} s"
              f"  = {r['tokens_per_second']:6.2f} tokens/s")
        runs.append(r)
    result = {"label": a.label, "server": a.server, "n_predict": a.n_predict, "suffix": a.suffix,
              "prompts": a.prompts.name, "runs": runs}
    if a.out:
        a.out.write_text(json.dumps(result, ensure_ascii=False, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
