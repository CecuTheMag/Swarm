#!/usr/bin/env python3
"""Рояк (Swarm) from Python: a client in one file, and the `swarm` command.

    from swarm import Swarm

    swarm = Swarm("https://swarm.example", "swk_...")
    job = swarm.run("pi", {"units": 16, "samples_per_unit": 1000000, "seed": 1})
    print(job.wait()["pi"])

Python 3.9 or later; nothing to install. The key is made in the network's page "API".
As a command: python3 swarm.py --help
SPDX-License-Identifier: GPL-3.0-or-later
"""

import argparse
import base64
import getpass
import hashlib
import json
import os
import pathlib
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

__all__ = ["Swarm", "Job", "SwarmError"]


class SwarmError(Exception):
    """What went wrong, in the server's words; `status` is the HTTP status, if there was one."""

    def __init__(self, message, status=None):
        super().__init__(message)
        self.status = status


class Operations:
    """Every operation of a network that its key may do."""

    # --- made from the API's description; do not edit ---

    def network(self):
        """The network"""
        return self._call("GET", self._path("/api/networks/{id}"))

    def devices(self):
        """Waiting ones first, then by last seen."""
        return self._call("GET", self._path("/api/networks/{id}/devices"))

    def health(self):
        """The faults the network's devices found in themselves in the last day, what was done, and patterns among them"""
        return self._call("GET", self._path("/api/networks/{id}/health"))

    def health_summary(self):
        """A model of the network sums up the day."""
        return self._call("POST", self._path("/api/networks/{id}/health/summary"))

    def jobs(self, *, hidden=None, until=None):
        """Fifty of the network's jobs, newest first"""
        return self._call("GET", self._path("/api/networks/{id}/jobs"), query={"hidden": hidden, "until": until})

    def create_job(self, body):
        """Queued"""
        return self._call("POST", self._path("/api/networks/{id}/jobs"), body=body)

    def delete_job(self, job):
        """(owners): the job, its results and what only it used, for good."""
        return self._call("DELETE", self._path("/api/networks/{id}/jobs/{job}", job=job))

    def get_job(self, job):
        """The job"""
        return self._call("GET", self._path("/api/networks/{id}/jobs/{job}", job=job))

    def update_job(self, job, body):
        """(admins): puts a finished job away, or takes it back out."""
        return self._call("PATCH", self._path("/api/networks/{id}/jobs/{job}", job=job), body=body)

    def accept_unchecked(self, job):
        """The owner accepts the results that wait for a second device (spec 0018): for a job that stalled because only one device is online."""
        return self._call("POST", self._path("/api/networks/{id}/jobs/{job}/accept-unchecked", job=job))

    def alignment(self, job, *, query=None, hit=None):
        """One hit of a finished sequence-alignment job, aligned (spec 0024). Computed on request, off the async runtime: one pair, at most 5·10⁷ cells of traceback."""
        return self._call("GET", self._path("/api/networks/{id}/jobs/{job}/alignment", job=job), query={"query": query, "hit": hit})

    def cancel_job(self, job):
        """Cancelled (or already finished)"""
        return self._call("POST", self._path("/api/networks/{id}/jobs/{job}/cancel", job=job))

    def job_effort(self, job):
        """What the job took: time, answers, and which computers worked"""
        return self._call("GET", self._path("/api/networks/{id}/jobs/{job}/effort", job=job))

    def job_image(self, job):
        """The image so far"""
        return self._call("GET", self._path("/api/networks/{id}/jobs/{job}/image.png", job=job))

    def leaderboard(self, job):
        """The configurations ranked by the units decided so far, so the console can show the sweep while it runs."""
        return self._call("GET", self._path("/api/networks/{id}/jobs/{job}/leaderboard", job=job))

    def model(self, job):
        """The best configuration's network. Devices never upload weights; training is deterministic, so the coordinator retrains the first run of the best configuration and gets the very weights the devices agreed on."""
        return self._call("GET", self._path("/api/networks/{id}/jobs/{job}/model.json", job=job))

    def programs_outputs(self, job):
        """(viewers): a program job's outputs, or a language-model job's answers as they are decided (spec 0017), in unit order."""
        return self._call("GET", self._path("/api/networks/{id}/jobs/{job}/outputs", job=job))

    def job_pictures(self, job):
        """The prompts whose picture is decided"""
        return self._call("GET", self._path("/api/networks/{id}/jobs/{job}/pictures", job=job))

    def job_picture(self, job, index):
        """The accepted picture of an image job's prompt (spec 0028)"""
        return self._call("GET", self._path("/api/networks/{id}/jobs/{job}/pictures/{index}", job=job, index=index))

    def timetable_drop(self, job):
        """(admins): back to the timetable the search found."""
        return self._call("DELETE", self._path("/api/networks/{id}/jobs/{job}/timetable", job=job))

    def timetable_get(self, job):
        """(members): the edit, or null."""
        return self._call("GET", self._path("/api/networks/{id}/jobs/{job}/timetable", job=job))

    def timetable_save(self, job, body):
        """(admins): saves an edit of `version`, or the first edit without one; 409 when someone saved since."""
        return self._call("PUT", self._path("/api/networks/{id}/jobs/{job}/timetable", job=job), body=body)

    def transcript_get(self, job):
        """(members): the corrected pieces."""
        return self._call("GET", self._path("/api/networks/{id}/jobs/{job}/transcript", job=job))

    def transcript_save(self, job, body):
        """(admins): corrects some pieces, all of them or none; 409 when someone changed one of them since."""
        return self._call("PUT", self._path("/api/networks/{id}/jobs/{job}/transcript", job=job), body=body)

    def members(self):
        """The network's members"""
        return self._call("GET", self._path("/api/networks/{id}/members"))

    def programs_list(self):
        """(viewers)."""
        return self._call("GET", self._path("/api/networks/{id}/programs"))

    def programs_create(self, body):
        """(admins): 201 for a new program, 200 when the network already had this module."""
        return self._call("POST", self._path("/api/networks/{id}/programs"), body=body)

    def programs_ask_review(self, program):
        """(admins): asks for review for the public network."""
        return self._call("POST", self._path("/api/networks/{id}/programs/{program}/review", program=program))

    def ready(self, *, template=None, model=None, iterations=None, job=None):
        """Whether such a job can run now"""
        return self._call("GET", self._path("/api/networks/{id}/ready"), query={"template": template, "model": model, "iterations": iterations, "job": job})

    def recordings_upload(self, body):
        """One piece of a recording."""
        return self._call("POST", self._path("/api/networks/{id}/recordings"), body=body)

    def schools_list(self):
        """(members)."""
        return self._call("GET", self._path("/api/networks/{id}/schools"))

    def schools_create(self, body):
        """(admins)."""
        return self._call("POST", self._path("/api/networks/{id}/schools"), body=body)

    def schools_delete(self, school):
        """(admins). Jobs searched for it keep their own copy."""
        return self._call("DELETE", self._path("/api/networks/{id}/schools/{school}", school=school))

    def schools_get(self, school):
        """(members)."""
        return self._call("GET", self._path("/api/networks/{id}/schools/{school}", school=school))

    def schools_save(self, school, body):
        """(admins): saves an edit of `version`; 409 when someone saved since."""
        return self._call("PUT", self._path("/api/networks/{id}/schools/{school}", school=school), body=body)

    def storage(self, *, days=None):
        """(admins): the room a network's jobs take, and what a setting would free. Changes nothing."""
        return self._call("GET", self._path("/api/networks/{id}/storage"), query={"days": days})

    def teams_list(self):
        """The network's latest team runs"""
        return self._call("GET", self._path("/api/networks/{id}/teams"))

    def teams_start(self, body):
        """Started"""
        return self._call("POST", self._path("/api/networks/{id}/teams"), body=body)

    def teams_get(self, run):
        """The run"""
        return self._call("GET", self._path("/api/networks/{id}/teams/{run}", run=run))

    def teams_cancel(self, run):
        """Cancelled (or already ended)"""
        return self._call("POST", self._path("/api/networks/{id}/teams/{run}/cancel", run=run))

    def teams_effort(self, run):
        """What the run's jobs took together"""
        return self._call("GET", self._path("/api/networks/{id}/teams/{run}/effort", run=run))

    def telemetry(self, *, from_=None, to=None, open_from=None, open_to=None, weekdays=None):
        """Idle telemetry of the network's devices during opening hours"""
        return self._call("GET", self._path("/api/networks/{id}/telemetry"), query={"from": from_, "to": to, "open_from": open_from, "open_to": open_to, "weekdays": weekdays})

    # --- end ---


class _NoRedirects(urllib.request.HTTPRedirectHandler):
    """The key goes to the address it was given for, and nowhere else."""

    def redirect_request(self, *args, **kwargs):
        return None


class Swarm(Operations):
    """One network, through its key."""

    def __init__(self, url, key, timeout=60):
        parts = urllib.parse.urlsplit(url)
        local = parts.hostname in ("localhost", "127.0.0.1", "::1")
        if parts.scheme != "https" and not (parts.scheme == "http" and local):
            raise SwarmError("the address must begin with https://")
        if not key or not key.isascii() or not key.isprintable():
            raise SwarmError("the key is missing or has strange characters")
        self.url = f"{parts.scheme}://{parts.netloc}"
        self.timeout = timeout
        self._key = key
        self._network = None
        self._opener = urllib.request.build_opener(_NoRedirects)

    def __repr__(self):
        return f"Swarm({self.url!r})"

    @property
    def network_id(self):
        if self._network is None:
            self._network = self._call("GET", "/api/key")["id"]
        return self._network

    def _path(self, path, **values):
        values["id"] = values.get("id") or self.network_id
        return path.format(**{k: urllib.parse.quote(str(v), safe="") for k, v in values.items()})

    def _call(self, method, path, query=None, body=None):
        query = {k: v for k, v in (query or {}).items() if v is not None}
        query = {k: str(v).lower() if isinstance(v, bool) else v for k, v in query.items()}
        url = self.url + path + ("?" + urllib.parse.urlencode(query) if query else "")
        headers = {"Authorization": f"Bearer {self._key}", "User-Agent": "swarm-python"}
        if isinstance(body, (bytes, bytearray)):
            headers["Content-Type"] = "application/octet-stream"
        elif body is not None:
            headers["Content-Type"] = "application/json"
            body = json.dumps(body).encode()
        # Only what reads is tried again: a job must not start twice.
        tries = 5 if method == "GET" else 1
        for attempt in range(1, tries + 1):
            request = urllib.request.Request(url, data=body, method=method, headers=headers)
            try:
                with self._opener.open(request, timeout=self.timeout) as response:
                    data = response.read()
                    if not data:
                        return None
                    if response.headers.get_content_type() == "application/json":
                        return json.loads(data)
                    return data
            except urllib.error.HTTPError as e:
                if attempt == tries or e.code not in (429, 502, 503, 504):
                    raise SwarmError(_reason(e), e.code) from None
            except (urllib.error.URLError, OSError) as e:
                if attempt == tries:
                    raise SwarmError(f"no connection to {self.url}: {getattr(e, 'reason', e)}") from None
            time.sleep(min(2 ** (attempt - 1), 8))

    def run(self, template, params, quorum=None):
        """Starts a job and returns it at once; `job.wait()` gives its result."""
        body = {"template": template, "params": params}
        if quorum is not None:
            body["quorum"] = quorum
        return Job(self, self.create_job(body))

    def job(self, id):
        """A job started before."""
        return Job(self, self.get_job(id))

    def run_program(self, module, inputs=None, count=None, args=b"", name=None, quorum=None):
        """Runs a WebAssembly program, a file or its bytes: once for each of `inputs` (bytes), or
        `count` times with the number (4 bytes, little-endian) and `args`."""
        if not isinstance(module, (bytes, bytearray)):
            name = name or pathlib.Path(module).stem
            module = pathlib.Path(module).read_bytes()
        digest = hashlib.sha256(module).hexdigest()
        program = next((p for p in self.programs_list() if p["sha256"] == digest), None)
        if program is None:
            program = self.programs_create({"name": name or "program", "module": _base64(module)})
        params = {"program": program["id"]}
        if inputs is not None:
            params["inputs"] = [_base64(i) for i in inputs]
        else:
            params["count"] = count
            params["args"] = _base64(args)
        return self.run("program", params, quorum)

    def search(self, queries, database, alphabet="protein", top=10):
        """Searches sequences: `queries` is {name: letters}, `database` a FASTA text."""
        queries = [{"name": n, "sequence": s} for n, s in queries.items()]
        params = {"alphabet": alphabet, "queries": queries, "database": database, "top": top}
        return self.run("sw", params)

    def ask(self, prompts, model, system=None, max_new_tokens=256):
        """Asks a language model; one prompt or a list, each a part of its own."""
        prompts = [prompts] if isinstance(prompts, str) else list(prompts)
        params = {"model": model, "prompts": prompts, "max_new_tokens": max_new_tokens}
        if system:
            params["system"] = system
        return self.run("ai", params)


class Job:
    """A job: `info` is what the server last said of it."""

    def __init__(self, swarm, info):
        self.swarm = swarm
        self.info = info
        self.id = info["id"]

    def __repr__(self):
        return f"Job({self.id!r}, {self.info['status']!r})"

    def refresh(self):
        self.info = self.swarm.get_job(self.id)
        return self.info

    def wait(self, timeout=None, progress=None):
        """Waits until the job is done and returns its result. `progress(done, total)` is
        called whenever more parts are ready."""
        start, pause, seen = time.monotonic(), 0.5, None
        while True:
            info = self.refresh()
            now = (info["units_done"], info["units_total"])
            if progress and now != seen:
                progress(*now)
            seen = now
            if info["status"] == "done":
                return info["result"]
            if info["status"] == "failed":
                raise SwarmError(info.get("error") or "the job failed")
            if timeout is not None and time.monotonic() - start > timeout:
                raise SwarmError(f"not ready after {timeout} s; the job goes on")
            time.sleep(pause)
            pause = min(pause * 1.5, 5)

    def outputs(self, timeout=None, progress=None):
        """Waits, then gives the parts' outputs in order: bytes of a program, text of a model."""
        self.wait(timeout, progress)
        outputs = self.swarm.programs_outputs(self.id)["outputs"]
        if self.info["template"] == "program":
            return [None if o is None else base64.b64decode(o) for o in outputs]
        return outputs

    def stop(self):
        self.info = self.swarm.cancel_job(self.id)
        return self.info


def _base64(data):
    return base64.b64encode(data).decode()


def _reason(e):
    try:
        said = json.loads(e.read())
        said = said.get("error", said) if isinstance(said, dict) else said
        said = said.get("message", said) if isinstance(said, dict) else said
        return str(said)
    except (ValueError, OSError):
        if 300 <= e.code < 400:
            return f"the address leads elsewhere ({e.headers.get('Location')}); give that one"
        return f"the server answered {e.code}"


# The command.


def _config():
    if os.name == "nt":
        base = os.environ.get("APPDATA") or pathlib.Path.home()
    else:
        base = os.environ.get("XDG_CONFIG_HOME") or pathlib.Path.home() / ".config"
    return pathlib.Path(base) / "swarm" / "client.json"


def _connect():
    saved = {}
    if _config().exists():
        saved = json.loads(_config().read_text())
    url = os.environ.get("SWARM_URL") or saved.get("url")
    key = os.environ.get("SWARM_KEY")
    if not key and url == saved.get("url"):
        key = saved.get("key")
    if not url or not key:
        raise SwarmError("sign in first: swarm login https://...")
    return Swarm(url, key)


def _login(args):
    key = getpass.getpass("Key (it is not shown): ") if sys.stdin.isatty() else sys.stdin.readline()
    swarm = Swarm(args.url, key.strip())
    network = swarm._call("GET", "/api/key")
    path = _config()
    path.parent.mkdir(parents=True, exist_ok=True)
    part = path.with_suffix(".part")
    part.unlink(missing_ok=True)
    # Readable by its user alone from the first byte.
    with os.fdopen(os.open(part, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w") as f:
        json.dump({"url": swarm.url, "key": key.strip()}, f)
    part.replace(path)
    print(f"Signed in to {network['name']}.")


def _logout(args):
    _config().unlink(missing_ok=True)
    print("The key is removed from this computer. To end it everywhere, cancel it on the site.")


def _status(args):
    network = _connect()._call("GET", "/api/key")
    if args.json:
        return _print(network)
    print(f"{network['name']}: {network['devices_online']} of {network['devices_total']} devices online")


def _jobs(args):
    jobs = _connect().jobs()
    if args.json:
        return _print(jobs)
    for j in jobs:
        print(f"{j['id']}  {j['status']:<9}  {j['units_done']:>6}/{j['units_total']:<6}  {j['template']}")


def _print(value):
    print(json.dumps(value, ensure_ascii=False, indent=2))


def _progress(done, total):
    if sys.stderr.isatty():
        print(f"\r{done} of {total} parts", end="\n" if done == total else "", file=sys.stderr)


def _finish(job, args):
    if args.detach:
        print(job.id)
        return
    print(f"job {job.id}", file=sys.stderr)
    try:
        _show(job, args)
    except KeyboardInterrupt:
        print(f"\nThe job goes on. Its result later: swarm result {job.id}", file=sys.stderr)
        raise


def _show(job, args):
    if job.info["template"] == "program":
        outputs = job.outputs(progress=_progress)
        if args.out:
            folder = pathlib.Path(args.out)
            folder.mkdir(parents=True, exist_ok=True)
            for i, o in enumerate(outputs):
                (folder / f"{i:05}.bin").write_bytes(o or b"")
            print(f"{len(outputs)} files in {folder}")
        else:
            for o in outputs:
                try:
                    print((o or b"").decode())
                except UnicodeDecodeError:
                    print("hex:" + o.hex())
    elif job.info["template"] == "ai":
        print("\n\n".join(o or "" for o in job.outputs(progress=_progress)))
    else:
        _print(job.wait(progress=_progress))


def _read(path):
    return sys.stdin.read() if path == "-" else pathlib.Path(path).read_text(encoding="utf-8")


def _run(args):
    _finish(_connect().run(args.template, json.loads(_read(args.params)), args.quorum), args)


def _program(args):
    inputs = None
    if args.inputs:
        inputs = [line.encode() for line in _read(args.inputs).splitlines() if line]
    job = _connect().run_program(
        args.module, inputs, args.count, bytes.fromhex(args.args), quorum=args.quorum
    )
    _finish(job, args)


def _search(args):
    queries, name = {}, "query"
    for line in _read(args.queries).splitlines():
        if line.startswith(">"):
            name = line[1:].strip()
        elif line.strip():
            queries[name] = queries.get(name, "") + "".join(line.split())
    job = _connect().search(queries, _read(args.database), args.alphabet, args.top)
    _finish(job, args)


def _ask(args):
    _finish(_connect().ask(args.text, args.model), args)


def _wait(args):
    _show(_connect().job(args.job), args)


def _stop(args):
    print(_connect().job(args.job).stop()["status"])


def _parser():
    parser = argparse.ArgumentParser(prog="swarm", description="Runs jobs on a network of Рояк (Swarm).")
    commands = parser.add_subparsers(dest="command", required=True, metavar="COMMAND")

    def add(name, do, help):
        command = commands.add_parser(name, help=help, description=help)
        command.set_defaults(do=do)
        return command

    def starts(command):
        command.add_argument("--detach", action="store_true", help="print the job's id and do not wait")
        command.add_argument("--out", help="a folder for a program's outputs, a file to a part")
        return command

    add("login", _login, "Saves an address and a key; asks for the key.").add_argument("url")
    add("logout", _logout, "Removes the saved key from this computer.")
    for name, do, help in [
        ("status", _status, "The network and its devices."),
        ("jobs", _jobs, "The network's latest jobs."),
    ]:
        add(name, do, help).add_argument("--json", action="store_true", help="everything, as JSON")

    run = starts(add("run", _run, "Runs a job of any kind."))
    run.add_argument("template", help="its kind: pi, pt, nn, sw, tt, ai, ...")
    run.add_argument("params", help="a JSON file with its parameters; - reads them from the input")
    run.add_argument("--quorum", type=int, help="how many devices must agree on each part")

    program = starts(add("program", _program, "Runs a WebAssembly program."))
    program.add_argument("module", help="the .wasm file")
    how = program.add_mutually_exclusive_group(required=True)
    how.add_argument("--inputs", help="a text file, a line to a part; - reads the input")
    how.add_argument("--count", type=int, help="this many parts, each given its number")
    program.add_argument("--args", default="", help="bytes after the number, in hex")
    program.add_argument("--quorum", type=int, help="how many devices must agree on each part")

    search = starts(add("search", _search, "Searches sequences in a FASTA file."))
    search.add_argument("queries", help="a FASTA file with what to look for")
    search.add_argument("database", help="a FASTA file to look in")
    search.add_argument("--alphabet", choices=["protein", "dna"], default="protein")
    search.add_argument("--top", type=int, default=10, help="results kept for each")

    ask = starts(add("ask", _ask, "Asks a language model."))
    ask.add_argument("text", nargs="+", help="a question; several are answered side by side")
    ask.add_argument("--model", required=True)

    result = add("result", _wait, "Waits for a job and prints its result.")
    result.add_argument("job")
    result.add_argument("--out", help="a folder for a program's outputs, a file to a part")
    add("stop", _stop, "Stops a job.").add_argument("job")
    return parser


def main(argv=None):
    args = _parser().parse_args(argv)
    try:
        args.do(args)
    except SwarmError as e:
        print(f"swarm: {e}", file=sys.stderr)
        return 1
    except (OSError, ValueError) as e:
        print(f"swarm: {e}", file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        return 130
    return 0


if __name__ == "__main__":
    sys.exit(main())
