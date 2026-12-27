"""Whether two graphics cards' pictures can be told from wrong ones (spec 0028, the gate of
31 January 2027, docs/gates-january.md). Only for measuring.

  image-gate.py draw honest|all SD_SERVER MODELS_DIR OUT_DIR   on each computer
  image-gate.py compare DIR DIR                                the first drew "all"
"""

import base64, json, os, struct, subprocess, sys, time, urllib.request, zlib

# Written down with the limit before any was drawn.
PROMPTS = [
    "a tractor ploughing a field in spring, photo",
    "a glass of water on a grey table",
    "children playing football in a school yard, crayon drawing",
    "a stone bridge over a river in autumn, watercolor",
    "a white rabbit on snow",
    "a crowded railway station, old photograph",
    "a red umbrella on an empty beach",
    "a plate of soup with parsley, seen from above",
    "an old windmill in fog",
    "a robot reading a book in a library",
    "a night sky with stars above dark hills",
    "a simple drawing of a house with a black pencil on white paper",
]
LIMIT = 0.20
PORT = 7789


def draw(what, server, models, out):
    os.makedirs(out, exist_ok=True)
    file = lambda name: os.path.abspath(os.path.join(models, name))
    here = os.path.dirname(os.path.abspath(server))
    log = open(os.path.join(out, "sd.log"), "w")
    # Without these sd-server picks its arithmetic by a speed probe on each card.
    fixed = ["--attn-type", "off", "--linear-type", "raw"]
    env = dict(os.environ, LD_LIBRARY_PATH=here, GGML_VK_DISABLE_F16="1")
    args = ["--listen-ip", "127.0.0.1", "--listen-port", str(PORT),
            "--diffusion-model", file("flux-2-klein-4b-Q4_0.gguf"),
            "--vae", file("flux2-vae.safetensors"), "--llm", file("Qwen3-4B-Q4_K_M.gguf")]
    run = subprocess.Popen([os.path.abspath(server), *args, *fixed], stdout=log, stderr=log, env=env, cwd=here)
    base = f"http://127.0.0.1:{PORT}"
    try:
        until = time.time() + 240
        while True:
            try:
                urllib.request.urlopen(base + "/sdcpp/v1/models/status", timeout=3).read()
                break
            except OSError:
                if run.poll() is not None or time.time() > until:
                    sys.exit("sd-server did not start; see " + log.name)
                time.sleep(1)

        def one(name, prompt, seed, steps):
            path = os.path.join(out, name + ".png")
            if os.path.exists(path):
                return
            began = time.time()
            body = {"prompt": prompt, "negative_prompt": "", "width": 512, "height": 512, "steps": steps,
                    "cfg_scale": 1.0, "seed": seed, "sampler_name": "euler"}
            request = urllib.request.Request(base + "/sdapi/v1/txt2img", json.dumps(body).encode(),
                                             {"content-type": "application/json"})
            answer = json.load(urllib.request.urlopen(request, timeout=900))
            with open(path, "wb") as f:
                f.write(base64.b64decode(answer["images"][0].split(",")[-1]))
            print(name, round(time.time() - began, 1), "s", flush=True)

        for i, prompt in enumerate(PROMPTS):
            one(f"honest-{i}", prompt, 200 + i, 4)
            if what == "all":
                one(f"seed-{i}", prompt, 1200 + i, 4)
                one(f"steps3-{i}", prompt, 200 + i, 3)
    finally:
        run.terminate()
        run.wait(20)


def grey(path):
    """The coordinator's 64×64 grey copy of an 8-bit RGB PNG, 0 to 1."""
    data = open(path, "rb").read()
    at, packed = 8, b""
    while at < len(data):
        size, kind = struct.unpack(">I4s", data[at:at + 8])
        body = data[at + 8:at + 8 + size]
        if kind == b"IHDR":
            width, height, depth, colour, _, _, interlaced = struct.unpack(">IIBBBBB", body)
            assert depth == 8 and colour in (2, 6) and not interlaced, path
        elif kind == b"IDAT":
            packed += body
        at += 12 + size
    raw, n = zlib.decompress(packed), 3 if colour == 2 else 4
    line, before = width * n, bytearray(width * n)
    sums, counts = [0] * 4096, [0] * 4096
    for y in range(height):
        kind, row = raw[y * (line + 1)], bytearray(raw[y * (line + 1) + 1:(y + 1) * (line + 1)])
        for x in range(line):
            a, b, c = row[x - n] if x >= n else 0, before[x], before[x - n] if x >= n else 0
            if kind == 1:
                add = a
            elif kind == 2:
                add = b
            elif kind == 3:
                add = (a + b) // 2
            elif kind == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                add = a if pa <= pb and pa <= pc else b if pb <= pc else c
            else:
                break
            row[x] = (row[x] + add) & 255
        for x in range(width):
            cell = y * 64 // height * 64 + x * 64 // width
            r, g, b = row[x * n:x * n + 3]
            sums[cell] += 299 * r + 587 * g + 114 * b
            counts[cell] += 1
        before = row
    return [s / c / 255000 for s, c in zip(sums, counts)]


def contrast(a):
    mean = sum(a) / len(a)
    return (sum((x - mean) ** 2 for x in a) / len(a)) ** 0.5


def differ(a, b):
    """The plain difference, and that divided by the mean contrast of the two."""
    plain = sum(abs(x - y) for x, y in zip(a, b)) / len(a)
    return plain, plain / max((contrast(a) + contrast(b)) / 2, 1e-9)


def compare(full, other):
    read = {}

    def of(folder, name):
        path = os.path.join(folder, name + ".png")
        if path not in read:
            read[path] = grey(path) if os.path.exists(path) else None
        return read[path]

    for what, folder, name in (("two cards", other, "honest"), ("another seed", full, "seed"), ("one step fewer", full, "steps3")):
        pairs = [(i, of(full, f"honest-{i}"), of(folder, f"{name}-{i}")) for i in range(len(PROMPTS))]
        found = [(i, *differ(a, b)) for i, a, b in pairs if a and b]
        if not found:
            continue
        plain, relative = sorted(f[1] for f in found), sorted(f[2] for f in found)
        right = sum((f[2] <= LIMIT) == (name == "honest") for f in found)
        print(f"{what}: {len(found)} pairs; plain {plain[0]:.3f} to {plain[-1]:.3f}; by contrast "
              f"{relative[0]:.3f} to {relative[-1]:.3f}; {right} on the right side of {LIMIT}")
        print("   ", " ".join(f"{i}:{r:.3f}" for i, _, r in found))


if __name__ == "__main__":
    if len(sys.argv) == 6 and sys.argv[1] == "draw" and sys.argv[2] in ("honest", "all"):
        draw(*sys.argv[2:])
    elif len(sys.argv) == 4 and sys.argv[1] == "compare":
        compare(*sys.argv[2:])
    else:
        sys.exit(__doc__)
