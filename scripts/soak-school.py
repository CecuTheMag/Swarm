#!/usr/bin/env python3
"""The school of the soak test (spec 0026): one private network in which real computers do
every kind of work Рояк has, over and over, and every answer that can be known is checked.

    python3 scripts/soak-school.py setup --url URL --out DIR       (SOAK_ADMIN=email:password)
    python3 scripts/soak-school.py run --url URL --out DIR --jobs JOBS --hours 12

`setup` makes the network and writes its join code and key into DIR/school.json. `run` has
four lanes at once: computing, the large model, the browsers' models, and the rest (programs,
pictures, tests for agents, the console's pages). Each piece of work is a line of
DIR/school.csv; at the end, a pass or fail for each kind. JOBS is scripts/soak-jobs.py's.
"""

import argparse
import csv
import itertools
import json
import os
import struct
import sys
import threading
import time
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "web/static/clients"))
from swarm import Swarm  # noqa: E402

WRITER = "qwen4-35b-a3b-ud-iq2_xxs"
LISTENER = "onnx-community/whisper-large-v3-turbo"
TALKER = "HuggingFaceTB/SmolLM2-360M-Instruct"
MINUTE = 60


def setup(args):
    email, password = os.environ["SOAK_ADMIN"].split(":", 1)
    cookie = ""

    def call(path, body):
        nonlocal cookie
        req = urllib.request.Request(args.url + path, data=json.dumps(body).encode(), headers={
            "content-type": "application/json", "origin": args.url, "cookie": cookie})
        with urllib.request.urlopen(req, timeout=20) as res:
            cookie = (res.headers.get("set-cookie") or cookie).split(";")[0]
            return json.load(res)

    call("/api/auth/login", {"email": email, "password": password})
    network = call("/api/networks", {"name": "Училище"})
    key = call(f"/api/networks/{network['id']}/keys", {"label": "soak"})["key"]
    path = os.path.join(args.out, "school.json")
    with os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT, 0o600), "w") as f:
        json.dump({"join": network["join_code"], "key": key}, f)


def must(ok, what):
    if not ok:
        raise AssertionError(what)


def fnv(data):
    h = 0xCBF29CE484222325
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & (1 << 64) - 1
    return struct.pack("<Q", h)


class School:
    def __init__(self, url, key, jobs):
        self.swarm = Swarm(url, key, timeout=20 * MINUTE)
        self.folder = jobs
        self.turn = itertools.count(1)

    def params(self, name):
        with open(os.path.join(self.folder, f"{name}.json"), encoding="utf-8") as f:
            return json.load(f)["params"]

    def expected(self, name):
        with open(os.path.join(self.folder, f"{name}.expect.json"), encoding="utf-8") as f:
            return json.load(f)

    def work(self, template, params, minutes=30):
        job = self.swarm.run(template, params)
        return job, job.wait(minutes * MINUTE)

    def wait_for(self, lane):
        """The lane's devices: a large model takes minutes to check and load."""
        asked = {"writing": {"template": "chat", "model": WRITER}, "browsers": {"template": "asr", "model": LISTENER},
                 "rest": {"template": "pytest"}}.get(lane)
        end = time.time() + 15 * MINUTE
        while asked and time.time() < end and self.swarm.ready(**asked)["obstacle"]:
            time.sleep(5)

    def raw(self, path, body):
        return self.swarm._call("POST", path, body=body)

    # Computing.

    def pi(self):
        _, r = self.work("pi", self.params("1-pi"))
        must(all(r[k] == v for k, v in self.expected("1-pi").items()), "another count")

    def render(self):
        job, _ = self.work("pt", self.params("2-render"))
        must(self.swarm.job_image(job.id)[:4] == b"\x89PNG", "no picture")

    def sweep(self):
        job, _ = self.work("nn", self.params("3-sweep"))
        must(self.swarm.leaderboard(job.id), "no leaderboard")
        must(self.swarm.model(job.id), "no model")

    def search(self):
        job, _ = self.work("sw", self.params("4-search"))
        must(self.swarm.alignment(job.id, query=0, hit=0), "no alignment")

    def timetable(self):
        params = self.params("7-timetable")
        school = self.swarm.schools_create({"school": params["school"]})
        job, r = self.work("tt", params)
        edit = self.swarm.timetable_save(job.id, {"slots": r["slots"], "pinned": [0, 1]})
        must(edit["cost"] == r["cost"], "the same timetable costs otherwise")
        self.swarm.schools_delete(school["summary"]["id"])

    # The large model, on the computers that hold it.

    def code(self):
        job, r = self.work("code", self.params("6-code"), 60)
        must(len(r["tasks"]) == len(self.params("6-code")["tasks"]), "tasks are missing")
        if r.get("check_job"):
            self.swarm.job(r["check_job"]).wait(30 * MINUTE)

    def chat(self):
        a, b = next(self.turn) + 20, 17
        r = self.raw("/v1/chat/completions", {"model": WRITER, "max_tokens": 2000, "messages": [
            {"role": "user", "content": f"What is {a} + {b}? Answer with the number only."}]})
        said = r["choices"][0]["message"]["content"] or ""
        must(str(a + b) in said, f"{a} + {b}: {said[:80]!r}")

    def texts(self):
        job, _ = self.work("chat", {"model": WRITER, "max_new_tokens": 200, "prompts": [
            "Обясни с едно изречение какво е фотосинтеза.", "Назови столицата на България."]}, 60)
        must(len([a for a in job.outputs() if a]) == 2, "answers are missing")

    def team(self):
        run = self.swarm.teams_start({
            "model": WRITER,
            "goal": "Write is_prime(n) and primes_below(n), which returns the list of primes under n.",
            "tests": "def test_small():\n    assert primes_below(12) == [2, 3, 5, 7, 11]\n\n"
                     "def test_prime():\n    assert is_prime(97) and not is_prime(91)\n"})
        end = time.time() + 90 * MINUTE
        while run["status"] not in ("done", "failed"):
            must(time.time() < end, f"still {run['status']}")
            time.sleep(10)
            run = self.swarm.teams_get(run["id"])
        must(run["status"] == "done", run.get("error"))
        must(run["result"]["module"].strip(), "no module")
        return f"{run['result']['passed']}/{run['result']['total']} tests, {run['result']['computers']} computers"

    # Models in the browsers, on the graphics card.

    def speech(self):
        with open(os.path.join(ROOT, "templates/asr/check.ulaw"), "rb") as f:
            said = f.read()
        quiet = b"\xff" * 16_000
        pieces, chunks, at = [said + quiet, quiet + said, quiet + said + quiet], [], 0
        for piece in pieces:
            up = self.swarm.recordings_upload(piece)
            chunks.append({"sha256": up["sha256"], "start_ms": at, "ms": up["ms"]})
            at += up["ms"]
        job, r = self.work("asr", {"model": LISTENER, "language": "bg", "chunks": chunks, "name": "урок"})
        texts = [s["text"].strip() for s in r["segments"]]
        must(len(texts) == 3 and all(len(t) > 20 for t in texts), f"heard {texts}")
        saved = self.swarm.transcript_save(job.id, {"pieces": [{"piece": 0, "text": "Поправено."}]})
        must("Поправено." in json.dumps(saved, ensure_ascii=False), "the correction is lost")
        return texts[0][:60]

    def browser_texts(self):
        _, r = self.work("ai", {"model": TALKER, "max_new_tokens": 48, "prompts": [
            "List three colours.", "What is the capital of France?", "Name a planet.", "Say hello."]})
        must(len(r["answers"]) == 4, "answers are missing")
        must("Paris" in json.dumps(r["answers"]), "no Paris")

    # The rest.

    def program(self):
        inputs = [f"{next(self.turn)}:{i}".encode() for i in range(16)]
        module = os.path.join(ROOT, "web/src/lib/program/fixtures/fnv.wasm")
        out = self.swarm.run_program(module, inputs=inputs).outputs(30 * MINUTE)
        must(out == [fnv(i) for i in inputs], "other outputs")

    def python_tests(self):
        _, r = self.work("pytest", self.params("5-python-tests"))
        must(all(r[k] == v for k, v in self.expected("5-python-tests").items()), "another number solved")

    def pictures(self):
        job, r = self.work("img", {"model": "test-sketch", "prompts": ["a lighthouse", "a fox"], "seed": next(self.turn)})
        must(len(r["images"]) == 2, "pictures are missing")
        must(self.swarm.job_picture(job.id, 0)[:4] == b"\x89PNG", "no picture")

    def agent_tests(self):
        r = self.raw("/v1/mcp", {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": "run_tests", "arguments": {
                "solutions": ["def f(x):\n    return x + 1\n", "def f(x):\n    return x\n"],
                "tests": "def test_f():\n    assert f(1) == 2\n"}}})["result"]
        must(not r.get("isError"), r["content"][0]["text"][:200])
        must([t["passed"] for t in r["structuredContent"]["versions"]] == [1, 0], "another verdict")

    def console(self):
        s = self.swarm
        for read in (s.network, s.devices, s.health, s.jobs, s.members, s.programs_list, s.schools_list,
                     s.storage, s.teams_list, s.telemetry):
            read()
        for job in s.jobs()[:3]:
            s.job_effort(job["id"])

    LANES = {
        "computing": ["pi", "render", "sweep", "search", "timetable"],
        "writing": ["chat", "code", "texts", "team"],
        "browsers": ["speech", "browser_texts"],
        "rest": ["program", "python_tests", "pictures", "agent_tests", "console"],
    }


def run(args):
    with open(os.path.join(args.out, "school.json")) as f:
        school = School(args.url, json.load(f)["key"], args.jobs)
    end = time.time() + args.hours * 3600
    lock, rows = threading.Lock(), []
    table = open(os.path.join(args.out, "school.csv"), "w", newline="", encoding="utf-8")
    write = csv.writer(table)
    write.writerow(["time", "work", "seconds", "ok", "detail"])

    def lane(lane_name, names):
        school.wait_for(lane_name)
        for name in itertools.cycle(names):
            if time.time() >= end:
                return
            start, ok = time.time(), True
            try:
                detail = getattr(school, name)() or ""
            except Exception as e:  # noqa: BLE001 - whatever went wrong is the finding
                ok, detail = False, f"{type(e).__name__}: {e}"[:300]
            with lock:
                rows.append((name, ok))
                write.writerow([round(start), name, round(time.time() - start, 1), "yes" if ok else "no", detail])
                table.flush()
            time.sleep(max(0, min(args.every, end - time.time())))

    lanes = [threading.Thread(target=lane, args=item) for item in School.LANES.items()]
    for t in lanes:
        t.start()
    for t in lanes:
        t.join()
    good = True
    for name in itertools.chain(*School.LANES.values()):
        results = [ok for n, ok in rows if n == name]
        passed = bool(results) and all(results)
        good &= passed
        print(f"{'PASS' if passed else 'FAIL'}  school, {name}: {sum(results)} of {len(results)} right", flush=True)
    sys.exit(0 if good else 1)


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("do", choices=["setup", "run"])
    p.add_argument("--url", required=True)
    p.add_argument("--out", required=True)
    p.add_argument("--jobs")
    p.add_argument("--hours", type=float, default=12)
    p.add_argument("--every", type=float, default=60, help="seconds a lane rests between two pieces of work")
    args = p.parse_args()
    (setup if args.do == "setup" else run)(args)


main()
