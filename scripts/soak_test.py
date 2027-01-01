"""What the endurance test measures and how it judges: python3 scripts/soak_test.py"""

import argparse
import os
import shutil
import subprocess
import tempfile
import time
import unittest

import soak

HOUR = 3600


def run(hours=4, memory=lambda h: 100_000, agent=lambda h: 50_000, skip=lambda h: False):
    """A run's readings, one a minute, where nothing is wrong but what the test makes wrong."""
    return [
        {"time": m * 60, "coordinator_kib": memory(m / 60), "clients_banned": 0, "agents_banned": 0,
         "open_files": 10, "open_files_most": 1000, "leases_overdue": 0, "units_waiting_long": 0,
         "db_bytes": m * 1000, "units_decided": m, "agent_kib@pc": agent(m / 60)}
        for m in range(hours * 60) if not skip(m / 60)
    ]


def judged(metrics, hours=4, stopped_at=None):
    args = argparse.Namespace(hours=hours, cheaters=0)
    rows = [({"status": "done", "correct": "yes", "seconds": 5, "submitted": m["time"]}, None) for m in metrics]
    return soak.judge(args, metrics, rows, 0, stopped_at)


class Judge(unittest.TestCase):
    def test_a_steady_run_passes(self):
        self.assertTrue(judged(run()).endswith("RESULT: PASS"), judged(run()))

    def test_growth_fails(self):
        out = judged(run(memory=lambda h: 100_000 + 10_000 * h))
        self.assertIn("FAIL  coordinator memory", out)
        self.assertTrue(out.endswith("RESULT: FAIL"))

    def test_a_run_stopped_early_does_not_pass(self):
        out = judged(run(), hours=12, stopped_at=4 * HOUR)
        self.assertIn("FAIL  the whole time was run: stopped after 4.0 of 12 h", out)
        self.assertTrue(out.endswith("RESULT: FAIL"))

    def test_lost_readings_fail(self):
        self.assertIn("FAIL  no more than ten minutes", judged(run(skip=lambda h: 2 < h < 2.5)))
        self.assertIn("FAIL  no more than ten minutes", judged(run(skip=lambda h: h > 3.7)))

    def test_an_agent_that_went_fails_and_one_that_never_was_does_not(self):
        self.assertIn("FAIL  pc agent memory grows < 10 %: no readings at the end",
                      judged(run(agent=lambda h: 50_000 if h < 3 else -1)))
        self.assertIn("SKIP  pc agent", judged(run(agent=lambda h: -1)))


@unittest.skipUnless(os.path.exists("/proc/self/status"), "needs /proc")
class Readings(unittest.TestCase):
    def test_swapped_memory_counts(self):
        with open("/proc/self/status") as f:
            held = {line.split(":")[0]: int(line.split()[1]) for line in f if line.startswith(("VmRSS", "VmSwap"))}
        self.assertAlmostEqual(soak.memory_kib(os.getpid()), sum(held.values()), delta=4096)

    def with_nvidia_smi(self, body):
        """The GPU's temperature as sampled, and how long it took."""
        with tempfile.TemporaryDirectory() as d:
            fake = os.path.join(d, "nvidia-smi")
            with open(fake, "w") as f:
                f.write(f"#!/bin/sh\n{body}\n")
            os.chmod(fake, 0o755)
            path, started = os.environ["PATH"], time.time()
            os.environ["PATH"] = f"{d}:{path}"
            try:
                return soak.remote_temps("local")[1], time.time() - started
            finally:
                os.environ["PATH"] = path

    def test_a_hanging_nvidia_smi_costs_only_its_own_reading(self):
        gpu, seconds = self.with_nvidia_smi("exec sleep 300")
        self.assertLess(seconds, 15)
        self.assertNotEqual(gpu, 91.5)
        self.assertEqual(self.with_nvidia_smi("echo 91.5")[0], 91.5)

    def test_every_agent_of_a_computer_counts(self):
        before = soak.agent_memory_kib("local")
        with tempfile.TemporaryDirectory() as d:
            program = os.path.join(d, "swarm-agent")
            shutil.copy(shutil.which("sh"), program)  # where sleep is one program of many, it needs its name
            agents = [subprocess.Popen([program, "-c", "read end"], stdin=subprocess.PIPE) for _ in range(2)]
            try:
                time.sleep(0.3)
                held = sum(soak.memory_kib(a.pid) for a in agents)
                self.assertGreater(held, 0)
                self.assertAlmostEqual(soak.agent_memory_kib("local"), max(before, 0) + held, delta=8192)
            finally:
                for a in agents:
                    a.kill()
                    a.communicate()

    def test_a_device_that_does_not_answer_costs_only_its_own_reading(self):
        def read(host):
            raise subprocess.TimeoutExpired("ssh", 30)
        self.assertEqual(soak.reading(-1, read, "pc"), -1)


if __name__ == "__main__":
    unittest.main()
