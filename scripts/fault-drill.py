#!/usr/bin/env python3
"""What breaks while a job runs (spec 0069): kills the coordinator, kills the database, cuts
every device's network and fills the database's disk, each in the middle of a job computed by
many simulated devices, and checks that the job ends with exactly the undisturbed answer.

    cargo build --release -p coordinator -p sim-worker
    python3 scripts/fault-drill.py [--devices 1000] [--only coordinator,database,network,disk]

Everything is its own and thrown away: a PostgreSQL container on memory, a coordinator and the
devices on this machine's ports 7790 to 7792. Exits with 1 if anything was lost.
"""

import argparse
import asyncio
import json
import os
import resource
import signal
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
API, WIRE, DB = 7790, 7791, 7792
NAME = "swarm-fault-drill"
UNITS, SAMPLES = 10_000, 4_096


def api(path, body=None):
    req = urllib.request.Request(
        f"http://127.0.0.1:{API}{path}",
        data=None if body is None else json.dumps(body).encode(),
        headers={"content-type": "application/json", "authorization": "Bearer drill"},
    )
    with urllib.request.urlopen(req, timeout=20) as res:
        return json.load(res)


def docker(*args, check=True):
    out = subprocess.run(["docker", *args], capture_output=True, text=True)
    if check and out.returncode:
        raise RuntimeError(out.stderr.strip())
    return out.stdout.strip()


def sql(query):
    return docker("exec", NAME, "psql", "-h", "127.0.0.1", "-U", "swarm", "-AtF,", "-c", query)


def until(what, seconds, ask):
    """Waits until `ask` is true, errors meaning not yet; returns how long it took."""
    start = time.time()
    while time.time() - start < seconds:
        try:
            if ask():
                return time.time() - start
        except (OSError, RuntimeError, ValueError, urllib.error.URLError):
            pass
        time.sleep(0.25)
    raise SystemExit(f"FAIL: {what} not within {seconds} s")


class Wire(threading.Thread):
    """The network between the devices and the coordinator. Cut, it goes silent: nothing
    passes and nobody is told, as when a router loses power."""

    def __init__(self):
        super().__init__(daemon=True)
        self.loop = asyncio.new_event_loop()
        self.up = asyncio.Event()
        self.up.set()

    def run(self):
        asyncio.set_event_loop(self.loop)
        self.loop.run_until_complete(asyncio.start_server(self.join, "127.0.0.1", WIRE, backlog=2048))
        self.loop.run_forever()

    async def join(self, reader, writer):
        await self.up.wait()
        try:
            r, w = await asyncio.open_connection("127.0.0.1", API)
        except OSError:
            writer.close()
            return
        await asyncio.gather(self.pass_on(reader, w), self.pass_on(r, writer))

    async def pass_on(self, reader, writer):
        try:
            while data := await reader.read(65536):
                await self.up.wait()
                writer.write(data)
                await writer.drain()
        except OSError:
            pass
        await self.up.wait()
        writer.close()

    def cut(self):
        self.loop.call_soon_threadsafe(self.up.clear)

    def mend(self):
        self.loop.call_soon_threadsafe(self.up.set)


class Drill:
    def __init__(self, devices, log):
        self.devices, self.log = devices, log
        self.coordinator = self.fleet = None
        # Slow enough that a job lasts about half a minute, whatever their number.
        self.delay = int(30_000 * devices / (2 * UNITS))

    def start_database(self):
        docker("rm", "-f", NAME, check=False)
        # Starts again by itself, as the server's container does; the data are in memory, so
        # that the disk can be filled without filling this machine's.
        docker(
            "run", "-d", "--name", NAME, "-p", f"127.0.0.1:{DB}:5432",
            "--tmpfs", "/var/lib/postgresql:size=700m", "-e", "POSTGRES_USER=swarm",
            "-e", "POSTGRES_PASSWORD=swarm", "--entrypoint", "sh", "postgres:18-alpine", "-c",
            "while :; do docker-entrypoint.sh postgres -c max_wal_size=128MB; sleep 5; done",
        )
        until("the database starts", 60, lambda: sql("SELECT 1") == "1")

    def start_coordinator(self):
        env = os.environ | {
            "DATABASE_URL": f"postgres://swarm:swarm@127.0.0.1:{DB}/swarm",
            "COORDINATOR_ADDR": f"127.0.0.1:{API}", "RUST_LOG": "warn",
            "SWARM_SUBMIT_TOKEN": "drill",
        }
        self.coordinator = subprocess.Popen(
            [f"{ROOT}/target/release/coordinator"], env=env, stdout=self.log, stderr=self.log, cwd=ROOT,
            # Started as servers start programs, with fewer files allowed than there are devices:
            # it has to raise that itself.
            preexec_fn=lambda: resource.setrlimit(resource.RLIMIT_NOFILE, (
                max(64, self.devices // 2), resource.getrlimit(resource.RLIMIT_NOFILE)[1])),
        )
        until("the coordinator starts", 60, lambda: urllib.request.urlopen(f"http://127.0.0.1:{API}/healthz", timeout=5))

    def start_fleet(self):
        self.fleet = subprocess.Popen(
            [f"{ROOT}/target/release/sim-worker", "--url", f"ws://127.0.0.1:{WIRE}/ws/worker",
             "-w", str(self.devices), "--delay-ms", str(self.delay), "--ramp", "5", "--reconnect"],
            stdout=self.log, stderr=self.log,
        )
        until("every device connects", 90, lambda: self.connected() >= self.devices)

    def stop(self):
        for p in (self.fleet, self.coordinator):
            if p and p.poll() is None:
                p.kill()
        docker("rm", "-f", NAME, check=False)

    @staticmethod
    def connected():
        return int(sql("SELECT count(*) FROM workers WHERE disconnected_at IS NULL"))

    @staticmethod
    def job(seed):
        return api("/api/jobs", {"template": "pi", "params": {"units": UNITS, "samples_per_unit": SAMPLES, "seed": seed}})["id"]

    def run(self, seed, fault=None):
        """One job, with `fault` once a quarter is done; its answer and what was seen."""
        start, id = time.time(), self.job(seed)
        seen = {}
        if fault:
            until("a quarter of the job", 120, lambda: api(f"/api/jobs/{id}")["units_done"] >= UNITS / 4)
            seen["mended"] = fault()
            before = until("the site answers again", 90, lambda: api(f"/api/jobs/{id}"))
            done = api(f"/api/jobs/{id}")["units_done"]
            seen["work goes on after"] = before + until("work goes on", 120, lambda: api(f"/api/jobs/{id}")["units_done"] > done)
        until("the job ends", 300, lambda: api(f"/api/jobs/{id}")["status"] in ("done", "failed"))
        job = api(f"/api/jobs/{id}")
        seen["job took"] = time.time() - start
        decided = int(sql(f"SELECT count(*) FROM units WHERE job_id = '{id}' AND output IS NOT NULL"))
        if job["status"] != "done" or decided != UNITS:
            raise SystemExit(f"FAIL: the job ended {job['status']} with {decided} of {UNITS} units: {job.get('error')}")
        return job["result"], seen

    # ---- The faults: each returns once what broke is whole again ----

    def coordinator_killed(self):
        self.coordinator.send_signal(signal.SIGKILL)
        self.coordinator.wait()
        time.sleep(5)
        self.start_coordinator()

    def database_killed(self):
        docker("exec", NAME, "sh", "-c", "kill -9 $(head -1 /var/lib/postgresql/*/docker/postmaster.pid)")
        until("the database starts again", 60, lambda: sql("SELECT 1") == "1")

    def network_cut(self):
        self.wire.cut()
        time.sleep(45)
        self.wire.mend()

    def disk_filled(self):
        fill = "/var/lib/postgresql/filler"
        docker("exec", NAME, "sh", "-c", f"dd if=/dev/zero of={fill} bs=1M 2>/dev/null", check=False)
        time.sleep(15)
        try:
            self.job(1)
            answer = "still accepted work"
        except urllib.error.HTTPError as e:
            answer = f"{e.code} {e.read().decode()[:160]}"
        except (OSError, urllib.error.URLError) as e:
            answer = f"no answer ({e})"
        if self.coordinator.poll() is not None:
            raise SystemExit("FAIL: the coordinator stopped when the disk was full")
        docker("exec", NAME, "rm", fill)
        until("the database works again", 60, lambda: sql("CREATE TEMP TABLE t (x int)") is not None)
        return f"a new job while it was full: {answer}"


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument("--devices", type=int, default=1000)
    args.add_argument("--only", default="coordinator,database,network,disk")
    args = args.parse_args()
    log = open(os.path.join(tempfile.mkdtemp(prefix="fault-drill-"), "log.txt"), "w")
    print(f"log: {log.name}", flush=True)
    d = Drill(args.devices, log)
    try:
        d.start_database()
        d.start_coordinator()
        d.wire = Wire()
        d.wire.start()
        d.start_fleet()
        print(f"{args.devices} devices connected", flush=True)
        # The same work undisturbed: the answer every other run must give.
        truth, seen = d.run(7)
        print(f"undisturbed: {seen['job took']:.0f} s", flush=True)
        faults = {
            "coordinator": ("coordinator killed, 5 s away", d.coordinator_killed),
            "database": ("database killed", d.database_killed),
            "network": ("every device's network cut for 45 s", d.network_cut),
            "disk": ("the database's disk full for 15 s", d.disk_filled),
        }
        for key in args.only.split(","):
            name, fault = faults[key]
            result, seen = d.run(7, fault)
            if result != truth:
                raise SystemExit(f"FAIL: {name}: another answer: {result} instead of {truth}")
            # As many as there are, no fewer and no more: one that left is not counted.
            back = until("exactly every device is back", 120, lambda: d.connected() == args.devices)
            print(
                f"{name}: same answer, {UNITS} units, {seen['job took']:.0f} s; work went on "
                f"{seen['work goes on after']:.1f} s after it was mended; all devices back"
                + (f" {back:.0f} s after the job" if back > 1 else " by the end of the job")
                + (f"; {seen['mended']}" if seen["mended"] else ""),
                flush=True,
            )
        banned = int(sql("SELECT count(*) FROM clients WHERE banned_at IS NOT NULL"))
        if banned:
            raise SystemExit(f"FAIL: {banned} honest devices were banned")
        print("PASS: nothing was lost, nobody honest was banned")
    finally:
        d.stop()


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    main()
