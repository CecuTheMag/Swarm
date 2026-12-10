#!/usr/bin/env python3
"""Whether a model split by layers fits a lab's PCs, and how to split it (spec 0017,
stage 2). Reads `swarm-agent info` from each PC, so the RAM bar is checked before
anything is downloaded.

    python3 plan.py --model-gb 18.6 --layers 48 info/*.txt

Each file holds one PC's `swarm-agent info` output; its name (without .txt) is the PC's
address for llama.cpp's --rpc. The bar: after loading, every PC keeps at least 25 % of its
RAM for the system. Each PC also needs room for its share of the KV cache and compute
buffers (--overhead-gb, measured in the spike).
"""

import argparse
import re
import sys
from dataclasses import dataclass
from pathlib import Path

MEMORY = re.compile(r"memory: ([\d.]+) GiB total, ([\d.]+) GiB available")


@dataclass
class Pc:
    name: str
    total_gb: float
    available_gb: float
    cpu: str = ""

    def lendable_gb(self, keep: float, overhead_gb: float) -> float:
        """What this PC can hold in weights: its free RAM, less the share kept for the
        system and its buffers; never below zero."""
        return max(0.0, self.available_gb - keep * self.total_gb - overhead_gb)


def parse_info(name: str, text: str) -> Pc:
    m = MEMORY.search(text)
    if not m:
        raise ValueError(f"{name}: no 'memory:' line (swarm-agent 0.1.0 or later prints it)")
    cpu = next((l.split(":", 1)[1].strip() for l in text.splitlines()
                if l.startswith("cpu features:")), "")
    return Pc(name, float(m.group(1)), float(m.group(2)), cpu)


@dataclass
class Plan:
    fits: bool
    capacity_gb: float
    layers: dict  # name -> layers
    tensor_split: str


def plan(pcs: list[Pc], model_gb: float, layers: int, keep: float = 0.25,
         overhead_gb: float = 0.5) -> Plan:
    """Layers to each PC in proportion to what it can hold, whole layers only, the
    rounding given to the PCs with the most room left."""
    caps = [pc.lendable_gb(keep, overhead_gb) for pc in pcs]
    capacity = sum(caps)
    fits = capacity >= model_gb and capacity > 0
    if capacity == 0:
        return Plan(False, 0.0, {pc.name: 0 for pc in pcs}, ",".join("0" for _ in pcs))
    per_layer = model_gb / layers
    # As many whole layers as each can hold, then the rest by largest remainder.
    exact = [layers * c / capacity for c in caps]
    given = [min(int(e), int(c // per_layer)) for e, c in zip(exact, caps)]
    order = sorted(range(len(pcs)), key=lambda i: caps[i] - given[i] * per_layer, reverse=True)
    i = 0
    while sum(given) < layers and i < 10 * len(pcs):
        k = order[i % len(order)]
        if (given[k] + 1) * per_layer <= caps[k] or not fits:
            given[k] += 1
        i += 1
    fits = fits and sum(given) == layers
    return Plan(fits, capacity, {pc.name: g for pc, g in zip(pcs, given)},
                ",".join(str(g) for g in given))


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--model-gb", type=float, required=True, help="size of the model file")
    ap.add_argument("--layers", type=int, required=True, help="the model's layers (Qwen3-30B-A3B: 48)")
    ap.add_argument("--keep", type=float, default=0.25, help="share of each PC's RAM kept for the system")
    ap.add_argument("--overhead-gb", type=float, default=0.5, help="KV cache and buffers per PC")
    ap.add_argument("--port", type=int, default=50052, help="rpc-server's port on each PC")
    ap.add_argument("info", nargs="+", type=Path, help="one `swarm-agent info` file per PC")
    a = ap.parse_args(argv)
    pcs = [parse_info(p.stem, p.read_text()) for p in a.info]
    p = plan(pcs, a.model_gb, a.layers, a.keep, a.overhead_gb)
    for pc in pcs:
        print(f"{pc.name:>20}  {pc.total_gb:5.1f} GiB total  {pc.available_gb:5.1f} free  "
              f"lends {pc.lendable_gb(a.keep, a.overhead_gb):4.1f}  -> {p.layers[pc.name]:2d} layers"
              f"  ({pc.cpu or 'cpu ?'})")
    print(f"\ncapacity {p.capacity_gb:.1f} GB for a {a.model_gb:.1f} GB model: "
          + ("FITS with the bar" if p.fits else "DOES NOT FIT with the bar"))
    if any("avx2" not in pc.cpu for pc in pcs if pc.cpu):
        print("note: PCs without AVX2 run llama.cpp's slower CPU kernels")
    print("\nllama-server flags:")
    print(f"  --rpc {','.join(f'{pc.name}:{a.port}' for pc in pcs)} --tensor-split {p.tensor_split}")
    return 0 if p.fits else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
