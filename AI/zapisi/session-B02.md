# Сесия Б02 — GPU ядра: π, path tracer, WASM

**Сесия:** `king/ef53b524` (27.10.2026) → `mac/23858036` (21.11.2026) → `mac/df8333de` (24.11.2026)
**Spec:** 0003, 0005, 0007, 0011, 0024
**Commit SHA-ове:** `1ef2e28`, `8d21af4`, `7f6246a`, `a84d6ea`, `046ef5e`, `3e3f507`, `eb306e8`

## Задача

Ядрата — ядрото на проекта. Те изчисляват π, path tracing, neural sweeps, timetables — всичко детерминистично. Трябва да работят на:
1. Rust (координатор, reference, test)
2. WGSL (WebGPU, браузър)
3. WASM (CPU fallback, браузър)

## Вход

Spec 0003: path tracer. Spec 0005: WASM fallback. Spec 0011: neural sweeps.

## Разговор (обобщение)

### Етап 1: π детерминация (27.10.2026)

Първото ядро — Monte Carlo π. Integer-only, counter-based RNG.

**Решение:** `lowbias32(pcg2d(i, base))` — чиста функция от координатите на единицата, не зависи от GPU thread scheduling.

**Открита грешка:** Първият генератор е biased — π отклонение 8σ. Причината: lattice bias от testing на grid corners (+1.2e-4) и hash bias от hashing на consecutive integers (z = +7.8). Fix: cell-centre sampling + `pcg2d` + `lowbias32`. 400 runs: z = +0.4, binomial variance.

**Детайл:** Grid bias ~1·10⁻⁶ от 16384² grid corners. Per-workgroup atomicAdd — integer addition е associative, значи total-ът е идентичен на всяко устройство.

### Етап 2: Path tracer (29.10.2026)

Spec 0003: ray tracing в браузъра.

**Дизайн:** Chunked dispatch — GPU watchdog limits. 2²² samples per dispatch. Each chunk produces partial image, next chunk continues. Coordonator aggregates partial results.

**WGSL kernel:** Compute shader with `@compute @workgroup_size(16, 16)`. Each thread computes one pixel, does up to 32 bounces. Light paths are integer-traced. Output: RGBA tile (128×128 px).

**Reference in Rust:** `kernels::path_tracer` — same algorithm, same random sequence. Used for verification.

### Етап 3: WASM fallback (28.10.2026)

Spec 0005: CPU fallback за устройства без WebGPU.

**Решение:** `kernels-wasm` crate — Rust compiled to WASM with `wasm-bindgen`. Same algorithms, same output. Browser worker loads WASM module and calls functions.

**Test:** `sim-worker --wasm` runs WASM kernels. Results compared to Rust reference — bit-exact match.

### Етап 4: Neural sweeps (3-4.11.2026)

Spec 0011: MNIST training on devices.

**Алгоритъм:** Integer-only neural net training. 5 layers, 784→300→100→30→10. Backpropagation with integer arithmetic (fixed-point 16.16). No float — bit-exact across devices.

**Training data:** Procedural handwritten digits (MNIST-like). Generated deterministically from seed.

**Verification:** Each device trains same model on same data → same weights (bit-exact). Coordinator compares digest of weights.

### Етап 5: Phone testing and Adreno fix (21-24.11.2026)

**Намерена грешка:** На Nothing Phone (1) (Adreno 642L) — first token correct, subsequent wrong. ONNX Runtime's WebGPU `subgroups` kernel hangs GPU (gpu timeout / gpu fault). Fused `SkipSimplifiedLayerNormalization` computes wrong tokens on Adreno.

**Fix:** `subgroups` disabled for all GPUs. Graph optimization level `basic` (no fusions). Verified: M1 Max 69→62 tok/s (8% cost). Phone: 3.2 tok/s, 19s median/answer, no GPU fault. 30/30 answers agree with Mac (9 identical, 21 near-tie at margins ≤0.23).

**Known-answer check:** Every model loaded → answers "List the first five planets..." → margin ≥0.8 on all tokens. Device that loads model wrongly → `failed { unfit: true }` → no units given.

## Проверка

- WGSL vs Rust: `just test-kernels` — vector comparison, bit-exact
- Browser e2e: Playwright WebGPU + CPU — kernel computation and result verification
- Real devices: M1 Max, Nothing Phone (1), Pixel 7 — speed measurements, thermal testing
- 13 school PCs (Intel i3 2011-2012, no WebGPU): path tracer 1920×1080 in ~70s, 2.1B light paths, 0 disagreements

## Бележки

- **Защо integer-only?** `f64 exp` differs between x86-64 libm and WebAssembly. Late acceptance hill climbing needs no floats.
- **Chunking rationale:** GPU watchdog reset at ~30s on weak GPUs. 2²² samples per dispatch keeps each under ~5s on all devices.
- **WGSL vector tests:** `templates/pi/vectors.json`, `templates/pt/vectors.json` — reference outputs for shader verification in CI.
