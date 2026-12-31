# Чужди ресурси и лицензи

Проектът е под GPL-3.0. Точните версии са в `Cargo.lock` и `pnpm-lock.yaml`; `cargo metadata` и
`pnpm licenses list` изброяват и непреките зависимости.

## Библиотеки (преки)

| Част | Библиотеки | Лиценз |
|---|---|---|
| Сървър и агент (Rust) | tokio, axum, tower-http, sqlx, serde, reqwest, utoipa, tracing, clap, uuid, argon2, zxcvbn, jiff, time, ts-rs, wgpu, wasmi, wasmparser, wasmtime, tray-icon, tao и други | MIT и/или Apache-2.0 (wasmtime: Apache-2.0 с изключението на LLVM) |
| Криптография | rustls, rcgen, aws-lc-rs, webpki-roots, minisign-verify | MIT, Apache-2.0, ISC, CDLA-Permissive-2.0 |
| Сайт | SvelteKit, Svelte, Vite, ECharts, uqr, swagger-ui | MIT, Apache-2.0 |
| ИИ в браузъра | @huggingface/transformers, onnxruntime-web | Apache-2.0, MIT |
| Настолно приложение | Tauri | MIT или Apache-2.0 |
| Шрифтове | Geologica, JetBrains Mono, Literata (Fontsource) | OFL-1.1 |

## Изтеглят се при пускане (с фиксиран SHA-256)

| Какво | Лиценз |
|---|---|
| SmolLM2-360M-Instruct (Hugging Face) | Apache-2.0 |
| Whisper large-v3 turbo (`onnx-community`) | MIT |
| Qwen4-35B-A3B, квантуван от Unsloth | Apache-2.0 |
| llama.cpp, stable-diffusion.cpp | MIT |
| CPython за WASI | PSF |

## Данни

| Какво | Източник и лиценз |
|---|---|
| Набори от белтъци (`web/static/proteins`) | [UniProt](https://www.uniprot.org) 2026_04, CC BY 4.0 |
| Ръкописни цифри (`templates/nn`) | MNIST (LeCun, Cortes, Burges), CC BY-SA 3.0; виж `templates/nn/MNIST.md` |
| Записи за измерване на речта (не са в хранилището) | FLEURS, CC BY 4.0 |

## Услуги

PostgreSQL, Caddy, Docker, GitHub Actions, Duck DNS, Let's Encrypt. Инструментите с ИИ,
използвани при разработката, са описани в [AI/](../AI/README.md).
