#!/usr/bin/env python3
"""Twelve hours without a break (spec 0026): submits a job every few minutes, samples the
coordinator, the database and the devices every minute, and judges the run at the end.

Runs on the coordinator's machine, next to its PostgreSQL container:

    python3 scripts/soak.py --url http://127.0.0.1:7710 --db swarm_soak --hours 12 \
        --jobs DIR [--every 120] [--devices "user@host1 user@host2"] [--cheaters 8] [--out DIR]

DIR holds the jobs to cycle through, one JSON file each (`{"template": …, "params": …}`),
in name order; a file NAME.json may come with NAME.expect.json, the parts of the result
it must have (a JSON object whose keys must be equal in the job's result). `--devices`
are SSH hosts whose `swarm-agent` memory and hottest CPU and GPU sensor are sampled (`local`:
this machine). Memory counts what the system has swapped out too, except on macOS and Windows,
which only say what is resident. `--cheaters` is how many simulated
cheaters were started: that many clients must end up banned, and no other.

Writes OUT/metrics.csv (one row a minute), OUT/jobs.csv (one row a job) and
OUT/summary.txt, the verdict on each criterion of the spec; a run stopped early (Ctrl-C, TERM)
is judged too, and does not pass.
"""

import argparse
import csv
import json
import os
import signal
import subprocess
import sys
import threading
import time
import urllib.request

LOCK = threading.Lock()
# The password for starting jobs, where the coordinator asks for one (SWARM_SUBMIT_TOKEN).
TOKEN = {"authorization": f"Bearer {os.environ['SOAK_TOKEN']}"} if os.environ.get("SOAK_TOKEN") else {}


def api(url, path, body=None, timeout=30):
    req = urllib.request.Request(
        url + path,
        data=None if body is None else json.dumps(body).encode(),
        headers={"content-type": "application/json", **TOKEN},
        method="GET" if body is None else "POST",
    )
    with urllib.request.urlopen(req, timeout=timeout) as res:
        return json.load(res)


def psql(container, db, sql):
    out = subprocess.run(
        ["docker", "exec", container, "psql", "-U", "swarm", "-d", db, "-AtF,", "-c", sql],
        capture_output=True, text=True, timeout=60,
    )
    if out.returncode != 0:
        raise RuntimeError(out.stderr.strip())
    return out.stdout.strip()


def memory_kib(pid):
    """What the process holds, resident or swapped out: a machine short of memory swaps, and the
    resident part alone then falls while the process grows."""
    try:
        with open(f"/proc/{pid}/status") as f:
            return sum(int(line.split()[1]) for line in f if line.startswith(("VmRSS:", "VmSwap:")))
    except OSError:
        return 0


def cpu_percent(pid):
    out = subprocess.run(["ps", "-o", "%cpu=", "-p", str(pid)], capture_output=True, text=True)
    return float(out.stdout.strip() or 0)


def open_files(pid):
    """What the process holds open, and the most it may (0 where there is no /proc)."""
    try:
        held = len(os.listdir(f"/proc/{pid}/fd"))
        with open(f"/proc/{pid}/limits") as f:
            most = next(line.split()[3] for line in f if line.startswith("Max open files"))
        return held, int(most)
    except (OSError, ValueError):
        return 0, 0


def shell(host):
    """How to run a command on a device: by SSH, or right here for `local`."""
    if host == "local":
        return ["sh", "-c"]
    return ["ssh", "-o", "ConnectTimeout=5", "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=accept-new", host]


# Each swarm-agent's memory in KiB: resident and swapped on Linux, resident on macOS.
AGENT_MEMORY = r"""
if [ -r /proc/self/status ]; then
  for p in $(pgrep -x swarm-agent); do awk '/^Vm(RSS|Swap):/ {s += $2} END {print s + 0}' /proc/$p/status; done
else ps -axo rss=,comm= | awk '/swarm-agent$/ {print $1}'; fi
"""


def agent_memory_kib(host):
    out = subprocess.run(
        [*shell(host), AGENT_MEMORY],
        capture_output=True, text=True, errors="replace", timeout=30, stdin=subprocess.DEVNULL,
    )
    values = [int(x) for x in out.stdout.split() if x.isdigit()]
    if values or host == "local":
        return sum(values) or -1
    # Windows: tasklist's CSV, memory as "45,284 K" (the separator depends on the locale).
    out = subprocess.run(
        [*shell(host),
         'tasklist /fi "imagename eq swarm-agent.exe" /fo csv /nh'],
        capture_output=True, text=True, errors="replace", timeout=30, stdin=subprocess.DEVNULL,
    )
    total = 0
    for line in out.stdout.splitlines():
        fields = [f.strip('"') for f in line.split('","')]
        if len(fields) >= 5 and fields[0].lower().startswith("swarm-agent"):
            digits = "".join(ch for ch in fields[4] if ch.isdigit())
            total += int(digits) if digits else 0
    return total or -1


# The hottest CPU and GPU sensor of a Linux machine, in °C: hwmon's temperatures by
# driver (coretemp for Intel, k10temp/zenpower for AMD; amdgpu, radeon, nouveau for
# graphics), and nvidia-smi for NVIDIA's own driver, which hwmon does not show. When that
# driver hangs, nvidia-smi can be neither waited for nor killed: it gets five seconds, on its
# own, and no second one is started beside it.
TEMPS = r"""
for h in /sys/class/hwmon/hwmon*; do n=$(cat $h/name 2>/dev/null)
  for t in $h/temp*_input; do [ -e "$t" ] && echo "$n $(cat $t)"; done; done
if command -v nvidia-smi >/dev/null && ! ps -eo stat=,comm= | grep -q '^D.*nvidia-smi'; then
  f=$(mktemp); nvidia-smi --query-gpu=temperature.gpu --format=csv,noheader,nounits >"$f" 2>/dev/null </dev/null &
  n=0; while kill -0 $! 2>/dev/null && [ $n -lt 25 ]; do sleep 0.2; n=$((n + 1)); done
  if kill -0 $! 2>/dev/null; then kill -9 $!; else awk '/^[0-9.]+$/ {printf "nvidia-smi %d\n", $1 * 1000}' "$f"; fi
  rm -f "$f"
fi
"""
CPU_SENSORS = {"coretemp", "k10temp", "zenpower", "cpu_thermal"}
GPU_SENSORS = {"amdgpu", "radeon", "nouveau", "nvidia-smi"}


def remote_temps(host):
    out = subprocess.run(
        [*shell(host), TEMPS],
        capture_output=True, text=True, errors="replace", timeout=30, stdin=subprocess.DEVNULL,
    )
    cpu, gpu = -1.0, -1.0
    for line in out.stdout.splitlines():
        parts = line.split()
        if len(parts) != 2 or not parts[1].lstrip("-").isdigit():
            continue
        celsius = int(parts[1]) / 1000
        if parts[0] in CPU_SENSORS:
            cpu = max(cpu, celsius)
        elif parts[0] in GPU_SENSORS:
            gpu = max(gpu, celsius)
    return cpu, gpu


def load_jobs(folder):
    jobs = []
    for name in sorted(os.listdir(folder)):
        if not name.endswith(".json") or name.endswith(".expect.json"):
            continue
        job = json.load(open(os.path.join(folder, name), encoding="utf-8"))
        expect_path = os.path.join(folder, name[: -len(".json")] + ".expect.json")
        expect = json.load(open(expect_path, encoding="utf-8")) if os.path.exists(expect_path) else None
        jobs.append((name, job, expect))
    if not jobs:
        sys.exit(f"no jobs in {folder}")
    return jobs


def submitter(args, jobs, rows, stop):
    """One job every `every` seconds, in turn; each followed until it finishes."""
    i = 0
    while not stop.is_set():
        name, job, expect = jobs[i % len(jobs)]
        i += 1
        try:
            created = api(args.url, "/api/jobs", job)
            row = {"job": created["id"], "file": name, "template": job["template"],
                   "submitted": time.time(), "status": created["status"], "seconds": "", "correct": ""}
        except Exception as e:  # noqa: BLE001 - a refused job is a result too
            row = {"job": "", "file": name, "template": job["template"], "submitted": time.time(),
                   "status": f"refused: {e}", "seconds": "", "correct": "no"}
        with LOCK:
            rows.append((row, expect))
        stop.wait(args.every)


def follow(args, rows, stop):
    """Finished jobs: their time and whether the result has what it must."""
    while not stop.is_set() or any(r["status"] in ("queued", "running") for r, _ in rows):
        with LOCK:
            open_rows = [(r, e) for r, e in rows if r["status"] in ("queued", "running")]
        for row, expect in open_rows:
            try:
                job = api(args.url, f"/api/jobs/{row['job']}")
            except Exception:  # noqa: BLE001 - try again next round
                continue
            if job["status"] in ("queued", "running"):
                continue
            with LOCK:
                row["status"] = job["status"]
                row["seconds"] = round((job["finished_at"] - job["created_at"]) / 1000, 1) if job.get("finished_at") else ""
                if job["status"] != "done":
                    row["correct"] = "no"
                elif expect is None:
                    row["correct"] = ""
                else:
                    result = job.get("result") or {}
                    row["correct"] = "yes" if all(result.get(k) == v for k, v in expect.items()) else "no"
        if stop.is_set() and time.time() > stop.deadline:
            break
        time.sleep(10)


METRICS = ["time", "coordinator_kib", "coordinator_cpu", "db_bytes", "db_connections",
           "leases_active", "leases_overdue", "units_decided", "units_waiting_long",
           "jobs_queued", "jobs_running", "jobs_done", "jobs_failed", "clients_banned",
           "agents_banned"]


def reading(missing, read, host):
    try:
        return read(host)
    except (OSError, subprocess.SubprocessError) as e:
        print(f"no {read.__name__} from {host}: {type(e).__name__}", file=sys.stderr)
        return missing


def sample(args, container, pid):
    row = {"time": round(time.time())}
    row["coordinator_kib"], row["coordinator_cpu"] = memory_kib(pid), cpu_percent(pid)
    q = psql(container, args.db, f"""
        SELECT pg_database_size('{args.db}'),
          (SELECT count(*) FROM pg_stat_activity WHERE datname = '{args.db}'),
          (SELECT count(*) FROM leases WHERE completed_at IS NULL AND released_at IS NULL),
          (SELECT count(*) FROM leases WHERE completed_at IS NULL AND released_at IS NULL
                                       AND issued_at < now() - interval '{args.max_lease} seconds'),
          (SELECT count(*) FROM units WHERE status = 'done'),
          (SELECT count(*) FROM units u JOIN jobs j ON j.id = u.job_id
             WHERE u.status IN ('pending', 'leased') AND j.status IN ('queued', 'running')
               AND u.created_at < now() - interval '30 minutes'),
          (SELECT count(*) FROM jobs WHERE status = 'queued'),
          (SELECT count(*) FROM jobs WHERE status = 'running'),
          (SELECT count(*) FROM jobs WHERE status = 'done'),
          (SELECT count(*) FROM jobs WHERE status = 'failed'),
          (SELECT count(*) FROM clients WHERE banned_at IS NOT NULL),
          (SELECT count(DISTINCT c.id) FROM clients c JOIN workers w ON w.client_id = c.id
             WHERE c.banned_at IS NOT NULL AND w.client_version LIKE 'swarm-agent%')
    """)
    for key, value in zip(METRICS[3:], q.split(",")):
        row[key] = int(value)
    row["open_files"], row["open_files_most"] = open_files(pid)
    for host in args.devices.split():
        # A device that does not answer costs its own readings, not the coordinator's.
        row[f"agent_kib@{host}"] = reading(-1, agent_memory_kib, host)
        row[f"cpu_c@{host}"], row[f"gpu_c@{host}"] = reading((-1.0, -1.0), remote_temps, host)
    return row


def growth(series, start, end):
    """Relative growth from the mean around `start` to the mean around `end`."""
    def around(t):
        near = [v for ts, v in series if abs(ts - t) <= 300 and v > 0]
        return sum(near) / len(near) if near else None
    a, b = around(start), around(end)
    return None if not a or b is None else (b - a) / a


def judge(args, metrics, rows, started, stopped_at=None):
    lines, ok = [], True

    def verdict(name, passed, detail):
        """passed is True, False, or None: not enough data to judge (a short run)."""
        nonlocal ok
        if passed is None:
            lines.append(f"SKIP  {name}: {detail}")
            return
        ok &= passed
        lines.append(f"{'PASS' if passed else 'FAIL'}  {name}: {detail}")

    end = metrics[-1]["time"]
    hour = 3600
    planned = started + args.hours * hour
    verdict("the whole time was run", stopped_at is None,
            f"{args.hours:g} h" if stopped_at is None
            else f"stopped after {(stopped_at - started) / hour:.1f} of {args.hours:g} h")
    until = min(planned, stopped_at or planned)
    times = [started, *(m["time"] for m in metrics if m["time"] < until), until]
    gap = max(b - a for a, b in zip(times, times[1:]))
    verdict("no more than ten minutes without a reading", gap <= 600, f"longest {gap / 60:.0f} min")
    jobs = [r for r, _ in rows]
    unfinished = [r for r in jobs if r["status"] != "done"]
    wrong = [r for r in jobs if r["correct"] == "no"]
    verdict("every job finishes, known answers right", not unfinished and not wrong,
            f"{len(jobs)} jobs, {len(unfinished)} not done, {len(wrong)} wrong")
    banned = metrics[-1]["clients_banned"]
    agents = metrics[-1]["agents_banned"]
    verdict("cheaters banned, nobody else", banned == args.cheaters and agents == 0,
            f"{banned} clients banned (cheaters started: {args.cheaters}), {agents} of them agents")
    series = [(m["time"], m["coordinator_kib"]) for m in metrics]
    long_enough = end - started >= 2 * hour
    g = growth(series, started + hour, end) if long_enough else None
    verdict("coordinator memory grows < 10 % after the first hour", None if g is None else g < 0.10,
            "the run is shorter than two hours" if g is None else f"{g:+.1%}")
    lines.append(f"INFO  coordinator memory: most {max(v for _, v in series) // 1024} MiB")
    files, allowed = max(m["open_files"] for m in metrics), metrics[-1]["open_files_most"]
    verdict("the coordinator holds at most half the files it may", None if not allowed else files <= allowed / 2,
            f"most at once {files} of {allowed}")
    for key in [k for k in metrics[0] if k.startswith("agent_kib@")]:
        host = key[len("agent_kib@"):]
        held = [(m["time"], m[key]) for m in metrics]
        g = growth(held, started + hour, end) if long_enough else None
        if g is not None:
            verdict(f"{host} agent memory grows < 10 %", g < 0.10, f"{g:+.1%}")
            continue
        # There after the first hour and silent at the end: it stopped, or its computer did.
        gone = long_enough and any(v > 0 for t, v in held if t >= started + hour - 300) \
            and not any(v > 0 for t, v in held if t >= end - 300)
        verdict(f"{host} agent memory grows < 10 %", False if gone else None,
                "no readings at the end" if gone
                else "no swarm-agent running there" if not any(v > 0 for _, v in held)
                else "no readings around the first hour" if long_enough
                else "the run is shorter than two hours")
    overdue = max(m["leases_overdue"] for m in metrics)
    waiting = max(m["units_waiting_long"] for m in metrics)
    verdict("no lease past its maximum, no unit waits 30 min", overdue == 0 and waiting == 0,
            f"most overdue leases at once: {overdue}; most units waiting > 30 min: {waiting}")

    def p95(lo, hi):
        times = sorted(r["seconds"] for r in jobs if r["seconds"] != "" and lo <= r["submitted"] < hi)
        return times[int(0.95 * (len(times) - 1))] if times else None

    second, last = p95(started + hour, started + 2 * hour), p95(end - hour, end)
    verdict("last hour's p95 job time within 25 % of the second hour's",
            None if not long_enough or second is None or last is None else last <= 1.25 * second,
            f"second hour {second} s, last hour {last} s")

    def bytes_per_unit(lo, hi):
        a = min((m for m in metrics if m["time"] >= lo), key=lambda m: m["time"], default=None)
        b = max((m for m in metrics if m["time"] <= hi), key=lambda m: m["time"], default=None)
        if not a or not b or b["units_decided"] <= a["units_decided"]:
            return None
        return (b["db_bytes"] - a["db_bytes"]) / (b["units_decided"] - a["units_decided"])

    first, final = bytes_per_unit(started + hour, started + 2 * hour), bytes_per_unit(end - hour, end)
    verdict("database bytes per unit, last hour within 25 % of the second",
            None if not long_enough or first is None or final is None else final <= 1.25 * max(first, 1),
            f"second hour {first and round(first)} B, last hour {final and round(final)} B")
    for key in [k for k in metrics[0] if k.startswith(("cpu_c@", "gpu_c@"))]:
        values = [m[key] for m in metrics if m[key] >= 0]
        if values:
            lines.append(f"INFO  {key}: hottest {max(values):.0f} °C, mean {sum(values) / len(values):.0f} °C")
    lines.append("RESULT: " + ("PASS" if ok else "FAIL"))
    return "\n".join(lines)


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("--url", required=True)
    p.add_argument("--db", required=True)
    p.add_argument("--jobs", required=True)
    p.add_argument("--hours", type=float, default=12)
    p.add_argument("--every", type=float, default=120)
    p.add_argument("--devices", default="")
    p.add_argument("--cheaters", type=int, default=0)
    p.add_argument("--max-lease", type=int, default=600)
    p.add_argument("--postgres", default=None, help="the PostgreSQL container (default: docker compose's)")
    p.add_argument("--coordinator-pid", type=int, default=None)
    p.add_argument("--out", default="soak-out")
    args = p.parse_args()

    container = args.postgres or subprocess.run(
        ["docker", "compose", "ps", "-q", "postgres"], capture_output=True, text=True).stdout.strip()
    pid = args.coordinator_pid or int(subprocess.run(
        ["pgrep", "-n", "-x", "coordinator"], capture_output=True, text=True).stdout.split()[0])
    jobs = load_jobs(args.jobs)
    os.makedirs(args.out, exist_ok=True)
    urllib.request.urlopen(args.url + "/healthz", timeout=10)  # the coordinator is up

    started = time.time()
    stop = threading.Event()
    stop.deadline = started + args.hours * 3600 + 1800  # half an hour to finish the last jobs
    rows, metrics, stopped_at = [], [], None
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    threads = [threading.Thread(target=submitter, args=(args, jobs, rows, stop), daemon=True),
               threading.Thread(target=follow, args=(args, rows, stop), daemon=True)]
    for t in threads:
        t.start()
    metrics_file = open(os.path.join(args.out, "metrics.csv"), "w", newline="")
    writer = None
    try:
        while True:
            now = time.time()
            if now >= started + args.hours * 3600 and not stop.is_set():
                stop.set()
            if stop.is_set() and (now > stop.deadline or not any(r["status"] in ("queued", "running") for r, _ in rows)):
                break
            try:
                row = sample(args, container, pid)
            except Exception as e:  # noqa: BLE001 - one bad sample is noted, not fatal
                print(f"sample failed: {e}", file=sys.stderr)
                time.sleep(60)
                continue
            metrics.append(row)
            if writer is None:
                writer = csv.DictWriter(metrics_file, fieldnames=list(row))
                writer.writeheader()
            writer.writerow(row)
            metrics_file.flush()
            print(f"{time.strftime('%H:%M')}  jobs done {row['jobs_done']} failed {row['jobs_failed']}  "
                  f"memory {row['coordinator_kib'] // 1024} MiB  db {row['db_bytes'] // 2**20} MiB  "
                  f"files {row['open_files']}  banned {row['clients_banned']}", flush=True)
            time.sleep(max(0, 60 - (time.time() - now)))
    except KeyboardInterrupt:
        stopped_at = time.time()
    finally:
        stop.set()
        metrics_file.close()
        with open(os.path.join(args.out, "jobs.csv"), "w", newline="") as f:
            w = csv.DictWriter(f, fieldnames=["job", "file", "template", "submitted", "status", "seconds", "correct"])
            w.writeheader()
            with LOCK:
                for r, _ in rows:
                    w.writerow(r)
    summary = judge(args, metrics, rows, started, stopped_at) if len(metrics) >= 2 else "too short to judge"
    open(os.path.join(args.out, "summary.txt"), "w").write(summary + "\n")
    print(summary)
    if not summary.endswith("PASS"):
        sys.exit(1 if stopped_at is None else 130)


if __name__ == "__main__":
    main()
