"""Tests of the spike's scripts, against a stand-in for llama-server (no model needed).

    python3 -m unittest discover scripts/split-spike
"""

import hashlib
import json
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import compare
import measure
import plan

INFO = """swarm-agent 0.1.0
cores: 4
memory: {total} GiB total, {free} GiB available
cpu features: avx
GPU: none usable (no GPU); the CPU computes everything
"""


class PlanTest(unittest.TestCase):
    def lab(self, n, total=4.0, free=3.5):
        return [plan.parse_info(f"pc{i}", INFO.format(total=total, free=free)) for i in range(n)]

    def test_reads_swarm_agent_info(self):
        pc = plan.parse_info("pc1", INFO.format(total=3.9, free=1.8))
        self.assertEqual((pc.total_gb, pc.available_gb, pc.cpu), (3.9, 1.8, "avx"))
        with self.assertRaises(ValueError):
            plan.parse_info("old", "cores: 4\n")

    def test_the_bar_keeps_a_quarter_and_the_buffers(self):
        pc = plan.Pc("a", 4.0, 3.5)
        self.assertAlmostEqual(pc.lendable_gb(0.25, 0.5), 2.0)
        self.assertEqual(plan.Pc("b", 4.0, 1.0).lendable_gb(0.25, 0.5), 0.0)

    def test_thirteen_lab_pcs_hold_a_3_bit_model_but_not_q4(self):
        # 13 PCs lending 2 GB each: 26 GB.
        self.assertTrue(plan.plan(self.lab(13), 14.7, 48).fits)
        tight = self.lab(13, free=2.6)  # 1.1 GB each: 14.3 GB
        self.assertFalse(plan.plan(tight, 18.6, 48).fits)

    def test_every_layer_placed_within_each_pcs_room(self):
        pcs = self.lab(5) + [plan.Pc("big", 16.0, 14.0)]
        p = plan.plan(pcs, 14.7, 48)
        self.assertTrue(p.fits)
        self.assertEqual(sum(p.layers.values()), 48)
        per_layer = 14.7 / 48
        for pc in pcs:
            self.assertLessEqual(p.layers[pc.name] * per_layer, pc.lendable_gb(0.25, 0.5) + 1e-9)
        self.assertGreater(p.layers["big"], p.layers["pc0"])
        self.assertEqual(p.tensor_split.count(","), len(pcs) - 1)


class Stub(BaseHTTPRequestHandler):
    """llama-server's two endpoints the scripts use, deterministic: the tokens are a
    hash of the prompt, unless `drift` changes one of them."""
    drift = False
    down_until = 0.0
    # Drop each completion's first connection without an answer, as an overflowing
    # listen backlog does.
    drop_first = False
    dropped = set()
    lock = threading.Lock()

    def log_message(self, *a):
        pass

    def do_POST(self):
        if time.monotonic() < Stub.down_until:
            self.send_error(503)
            return
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        if self.path == "/completion" and Stub.drop_first:
            with Stub.lock:
                first = body["prompt"] not in Stub.dropped
                Stub.dropped.add(body["prompt"])
            if first:
                self.close_connection = True
                return
        if self.path == "/apply-template":
            out = {"prompt": "|".join(m["content"] for m in body["messages"])}
        else:
            h = hashlib.sha256(body["prompt"].encode()).digest()
            tokens = list(h[:20])
            if Stub.drift:
                tokens[-1] ^= 1
            out = {"content": "x", "tokens": tokens,
                   "timings": {"predicted_n": len(tokens), "predicted_per_second": 10.0}}
        data = json.dumps(out).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


class StubServer(ThreadingHTTPServer):
    # Room for every stream's connection at once: with the default backlog of 5, Linux
    # resets the connections beyond it when 16 streams connect together (macOS queues
    # them, so it passed there).
    request_queue_size = 64


class MeasureTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = StubServer(("127.0.0.1", 0), Stub)
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()
        cls.url = f"http://127.0.0.1:{cls.server.server_address[1]}"
        cls.prompts = json.loads((measure.HERE / "prompts.json").read_text())

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()

    def setUp(self):
        Stub.drift = False
        Stub.down_until = 0.0
        Stub.drop_first = False
        Stub.dropped = set()

    def measure(self, streams):
        runs = [measure.run(self.url, self.prompts, s, 32, 10, "") for s in streams]
        return {"runs": runs}

    def test_the_prompt_set(self):
        ids = [p["id"] for p in self.prompts]
        self.assertEqual(len(ids), 20)
        self.assertEqual(len(set(ids)), 20)

    def test_runs_count_tokens_at_each_number_of_streams(self):
        r = self.measure([1, 4, 16])
        for run, s in zip(r["runs"], [1, 4, 16]):
            self.assertEqual(run["streams"], s)
            self.assertEqual(run["tokens"], 20 * 20)
            self.assertEqual(len(run["answers"]), 20)
            self.assertGreater(run["tokens_per_second"], 0)

    def test_a_dropped_connection_is_asked_again(self):
        ref = self.measure([4])
        Stub.drop_first = True
        r = self.measure([4])
        self.assertEqual(len(Stub.dropped), 20)
        self.assertEqual(r["runs"][0]["tokens"], 20 * 20)
        self.assertTrue(compare.compare(ref, r)["meets_bar"])

    def test_agreement_with_the_reference(self):
        ref = self.measure([1])
        same = compare.compare(ref, self.measure([1, 4]))
        self.assertTrue(same["meets_bar"])
        self.assertEqual(same["runs"][1]["share"], 1.0)
        Stub.drift = True  # one token in twenty differs: 95 % exactly
        drifted = compare.compare(ref, self.measure([1]))
        self.assertAlmostEqual(drifted["runs"][0]["share"], 0.95)
        self.assertTrue(drifted["meets_bar"])
        self.assertEqual(compare.agreement([1, 2, 3], [1, 2]), (2, 3))

    def test_recovery_after_a_lost_pc(self):
        ref = self.measure([1])
        Stub.down_until = time.monotonic() + 3  # a PC powered off, the head restarted
        r = measure.until_recovered(self.url, self.prompts, ref, 32, 2, "", give_up=30)
        self.assertTrue(r["recovered"])
        self.assertTrue(r["same_as_reference"])
        self.assertGreater(r["recovery_seconds"], 0)


if __name__ == "__main__":
    unittest.main()
