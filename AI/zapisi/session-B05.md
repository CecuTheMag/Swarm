# Сесия Б05 — ИИ на роя: SmolLM2, Qwen4, near-tie verification

**Сесия:** `mac/23858036` (21.11.2026) → `mac/df8333de` (24.11.2026) → `mac/f818320f` (05.12.2026) → `mac/f9d01da7` (08-15.12.2026)
**Spec:** 0017, 0025, 0027, 0033, 0034
**Commit SHA-ове:** `cadb24d`, `517b6c99`, `f818320f`, `f9d01da7`, `fe93cfc`, `dea34a5`

## Задача

ИИ като функционалност на роя: малки модели в браузъра (SmolLM2), големи модели на компютрите (Qwen4-35B), агенти за програмиране.

## Вход

Spec 0017: AI на роя. Jury-то иска „голям модел, не само малки в браузъра."

## Разговор (обобщение)

### Етап 1: SmolLM2 в браузъра (21.11.2026)

Spec 0017 phase 1: transformers.js + ONNX Runtime Web.

**Решение:** SmolLM2-360M-Instruct (q4f16, 273 MB) — Apache-2.0, fits in browser GPU memory. Downloaded once, cached in Cache Storage.

**Model catalog:** `templates/ai/catalog.json` — pinned by SHA-256 like kernels. Each model: files, size, license, min_device.

**Verification challenge:** Float point differs between GPUs. Solution: near-tie rule (ε = 0.5) + known-answer check at load.

### Етап 2: Adreno bug fix (21.11.2026)

**Намерена грешка:** На Nothing Phone (1) — first token correct, subsequent wrong. GPU lost after 14 tokens. ONNX Runtime `subgroups` hangs Adreno. Fused `SkipSimplifiedLayerNormalization` computes wrong tokens.

**Fix:** `subgroups` off for all GPUs. Graph optimization `basic`. M1 Max: 69→62 tok/s (8% cost). Phone: 3.2 tok/s, stable, 30/30 agree with Mac.

**Known-answer:** „List the first five planets..." — 20 tokens, margin ≥0.8. Device that fails → `failed { unfit: true }` — no charge, no more units for that job.

### Етап 3: Near-tie rule (21.11.2026)

Measured on M1 Max: Chrome vs WebKit agree 34/50 prompts exactly. All other partings at margins ≤0.31. Exact agreement would punish 1/3 honest answers.

**Rule:** Two answers agree if identical up to first different token AND both chose it by margin < ε (0.5), never at token 0 (16/150 honest first tokens were <0.5).

### Етап 4: Qwen4-35B on lab PCs (05-10.12.2026)

Spec 0027: Agent runtime layer. /v1/models + /v1/chat/completions.

**Decision:** Qwen4-35B-A3B UD-IQ2_XXS GGUF (23 GB) — runs on lab PCs with enough RAM. llama.cpp compiled from source (1.1.1) — Homebrew 0.9.0 can't load Qwen4.

**Architecture:** llama-server started lazily, stopped after 2 idle minutes. Agent passes `--ngl 99` (disable auto-fit) + `--n-cpu-moe 99` (avoid OOM on RTX).

**Hermes Agent test:** 17 tests pass, 68s, 3 requests (52s first turn = 12k-token prompt on CPU experts). Overhead ≈0.14s/request.

### Етап 5: Coding agent — AI writes, swarm checks (10.12.2026)

Spec 0025 phase 3: MBPP benchmark.

**Results:** 385/500 solved (77%), 767 tasks/hour, 0 disagreements on hidden tests. 59 passed visible but caught by hidden.

**Sandbox:** CPython compiled to WASM, no network, no filesystem access, fixed clock. Two machines → byte-identical results.

**Found:** Linux (ext4) lists folders in hash order, macOS by name → different object addresses → `os.listdir` differs. Fix: stdlib from one zip built in path order, runner sorts listdir/scandir. Now byte-identical on Mac, King, ThinkPad.

## Проверка

- Rust: 284+ tests (nextest)
- Browser: 8/8 e2e AI tests in 4 engines
- Real model: 517b6c99 — Qwen4 on King (RTX 4060) + ThinkPad (Ryzen 7)
- MBPP: 385/500, 767 tasks/h, 0 disagreements
- Hermes: 17 tests pass in 68s

## Бележки

- **No honeypots for LM yet:** Cross-GPU near-ties + 2 honeypot failures = ban. Waiting for better data.
- **Model download bottleneck:** Home line at ~20MB/s. 273MB model to 30 phones = gigabytes. Solutions: CDN mirror, lab node, preload before demo.
- **Temperature 0.2 for agents:** Not greedy (temperature 0) — allows slight variation but not random. For coding, deterministic is better.
- **Context limits:** 8192 tokens default, 65536 for agents (Hermes needs ≥64k).
