/// <reference lib="webworker" />
// Runs kernels off the main thread. Only kernels bundled with the site can run,
// and only when their hash matches the one the coordinator pinned for the unit.
//
// Kernels run on the GPU (WebGPU) when there is one, otherwise on the CPU
// (WebAssembly). A template's pinned hash is that of its WGSL source; the CPU
// fallback runs the same template version, built from the Rust reference that the
// shared test vectors check against the WGSL kernel.

import { GpuUnavailableError, requestGpu } from '#lib/gpu/device.ts';
import { sha256Hex } from '#lib/gpu/hash.ts';
import { createPiKernel } from '#lib/gpu/pi.ts';
import { createPtKernel } from '#lib/gpu/pt.ts';
import { createNnKernel } from '#lib/gpu/nn.ts';
import { loadNnReference } from '#lib/nn.ts';
import { cpuThreads, createCpuPool } from '#lib/cpu/pool.ts';
import { runCpuPi } from '#lib/cpu/pi.ts';
import { renderCpuPt } from '#lib/cpu/pt.ts';
import { trainCpuNn } from '#lib/cpu/nn.ts';
import { solveCpuTt } from '#lib/cpu/tt.ts';
import { database, searchCpuSw } from '#lib/cpu/sw.ts';
import { createSwKernel, type SwKernel } from '#lib/gpu/sw.ts';
import { encodeRgb } from '#lib/pt.ts';
import { fromBase64, sha256OfBytes, toBase64 } from '#lib/bytes.ts';
import { ProgramRunner } from '#lib/program/runner.ts';
import {
	aiCatalogText,
	asrCatalogText,
	asrCheckUrl,
	nnShader,
	piShader,
	ptShader,
	swVectorsText,
	ttVectorsText
} from '#lib/templates.ts';
import { createAiRunner, type AiRunner, type ModelLoading } from '#lib/ai/runner.ts';
import { UnfitError } from '#lib/ai/check.ts';
import { decodeUlaw } from '#lib/speech.ts';
import type { ComputeRequest, ComputeResponse } from './compute-messages.ts';
import type { Backend } from '#lib/protocol/Backend.ts';
import type { DeviceInfo } from '#lib/protocol/DeviceInfo.ts';
import type { JsonValue } from '#lib/protocol/serde_json/JsonValue.ts';
import type { PiUnitParams } from '#lib/protocol/PiUnitParams.ts';
import type { PtUnitParams } from '#lib/protocol/PtUnitParams.ts';
import type { NnUnitParams } from '#lib/protocol/NnUnitParams.ts';
import type { ProgramUnitParams } from '#lib/protocol/ProgramUnitParams.ts';
import type { TemplateRef } from '#lib/protocol/TemplateRef.ts';
import type { TtUnitParams } from '#lib/protocol/TtUnitParams.ts';
import type { SwUnitParams } from '#lib/protocol/SwUnitParams.ts';
import type { AiCatalog } from '#lib/protocol/AiCatalog.ts';
import type { AiUnitParams } from '#lib/protocol/AiUnitParams.ts';
import type { AsrCatalog } from '#lib/protocol/AsrCatalog.ts';
import type { AsrUnitParams } from '#lib/protocol/AsrUnitParams.ts';

interface Kernel {
	sha256: string;
	run(params: JsonValue, signal: AbortSignal): Promise<JsonValue>;
}

let kernels: Map<string, Kernel> | undefined;
// Units computing now; a CPU device trains several networks at once.
const current = new Set<AbortController>();

// A network's own programs (spec 0012), checked against their pinned hash and run
// without imports in a thread of their own.
const programs = new ProgramRunner();

const post = (msg: ComputeResponse) => self.postMessage(msg);

/** At most four times a second while a model downloads. */
let told = 0;
function tellLoading(state: ModelLoading | null) {
	const now = performance.now();
	if (state !== null && state !== 'preparing' && now - told < 250) return;
	told = now;
	post({ kind: 'loading', state });
}

type Run = (params: JsonValue, signal: AbortSignal) => Promise<JsonValue>;
type Hashes = Record<'pi' | 'pt' | 'nn' | 'tt' | 'sw' | 'ai' | 'asr', string>;

/** Sets up the kernels on the GPU, or on the CPU if there is none or `backend` asks for it. */
async function init(backend?: Backend): Promise<DeviceInfo> {
	const hashes = {
		pi: await sha256Hex(piShader),
		pt: await sha256Hex(ptShader),
		nn: await sha256Hex(nnShader),
		tt: await sha256Hex(ttVectorsText),
		sw: await sha256Hex(swVectorsText),
		ai: await sha256Hex(aiCatalogText),
		asr: await sha256Hex(asrCatalogText)
	};
	if (backend !== 'wasm') {
		try {
			return await initGpu(hashes);
		} catch (e) {
			if (!(e instanceof GpuUnavailableError)) throw e;
		}
	}
	return initCpu(hashes);
}

/**
 * Timetables run on the CPU on every device (spec 0013); a device with a GPU makes its
 * CPU threads only once a timetable unit arrives.
 */
let cpuForTimetables: ReturnType<typeof createCpuPool> | undefined;

function register(
	hashes: Hashes,
	pi: Run,
	pt: Run,
	nn: Run,
	pool?: ReturnType<typeof createCpuPool>,
	gpuDevice?: GPUDevice
) {
	const tt: Run = async (params, signal) => {
		const threads = (pool ??= cpuForTimetables ??= createCpuPool(cpuThreads()));
		return { ...(await solveCpuTt(threads, params as TtUnitParams, signal)) };
	};
	// Sequence alignment (spec 0024): on the GPU when there is one and its kernel gives
	// every known answer (checked on the first unit); otherwise on the CPU threads.
	let swGpu: Promise<SwKernel | undefined> | undefined;
	const sw: Run = async (params, signal) => {
		const p = params as SwUnitParams;
		if (gpuDevice) {
			swGpu ??= createSwKernel(gpuDevice).catch((e) => {
				console.warn('sequence alignment stays on the CPU:', e);
				return undefined;
			});
			const kernel = await swGpu;
			if (kernel) return { ...(await kernel.run(p, await database(p.database), signal)) };
		}
		const threads = (pool ??= cpuForTimetables ??= createCpuPool(cpuThreads()));
		return { ...(await searchCpuSw(threads, p, signal)) };
	};
	// Language models (spec 0017) on the GPU when there is one; the runtime and the model
	// load with the first such unit.
	let ai: AiRunner | undefined;
	const models = () =>
		(ai ??= createAiRunner(
			JSON.parse(aiCatalogText) as AiCatalog,
			{
				catalog: JSON.parse(asrCatalogText) as AsrCatalog,
				check: async () => {
					const res = await fetch(asrCheckUrl);
					if (!res.ok) throw new Error(`could not download the check sentence: ${res.status}`);
					return decodeUlaw(new Uint8Array(await res.arrayBuffer()));
				}
			},
			pool ? 'wasm' : 'webgpu',
			tellLoading
		));
	const runAi: Run = async (params, signal) => ({
		...(await models().run(params as AiUnitParams, signal))
	});
	// Speech (spec 0036): the piece's sound, checked against its hash, then Whisper.
	const runAsr: Run = async (params, signal) => {
		const p = params as AsrUnitParams;
		const res = await fetch(`/api/blobs/${p.audio}.json`, { signal, cache: 'no-store' });
		if (!res.ok) throw new Error(`could not download the sound: ${res.status}`);
		const bytes = new Uint8Array(await res.arrayBuffer());
		if ((await sha256OfBytes(bytes)) !== p.audio) {
			throw new Error('sound hash mismatch; refusing to run');
		}
		return { ...(await models().transcribe(p, decodeUlaw(bytes), signal)) };
	};
	kernels = new Map([
		['pi@1', { sha256: hashes.pi, run: pi }],
		['pt@1', { sha256: hashes.pt, run: pt }],
		['nn@1', { sha256: hashes.nn, run: nn }],
		['tt@1', { sha256: hashes.tt, run: tt }],
		['sw@1', { sha256: hashes.sw, run: sw }],
		['ai@1', { sha256: hashes.ai, run: runAi }],
		['asr@1', { sha256: hashes.asr, run: runAsr }]
	]);
}

async function initGpu(hashes: Hashes): Promise<DeviceInfo> {
	const gpu = await requestGpu();
	const pi = createPiKernel(gpu.device);
	const pt = createPtKernel(gpu.device);
	// The network kernel needs the WebAssembly reference (dataset, initial weights);
	// loaded only once a network unit arrives.
	let nn: ReturnType<typeof createNnKernel> | undefined;
	register(
		hashes,
		async (params, signal) => ({ ...(await pi.run(params as PiUnitParams, signal)) }),
		async (params, signal) => ({ ...(await pt.run(params as PtUnitParams, signal)) }),
		async (params, signal) => {
			nn ??= createNnKernel(gpu.device, await loadNnReference());
			return { ...(await nn.run(params as NnUnitParams, signal)) };
		},
		undefined,
		gpu.device
	);
	gpu.device.lost.then((info: GPUDeviceLostInfo) => {
		kernels = undefined;
		post({ kind: 'device_lost', reason: info.message });
	});
	return gpu.info;
}

function initCpu(hashes: Hashes): DeviceInfo {
	const pool = createCpuPool(cpuThreads());
	register(
		hashes,
		async (params, signal) => ({ ...(await runCpuPi(pool, params as PiUnitParams, signal)) }),
		async (params, signal) => ({
			rgb: encodeRgb(await renderCpuPt(pool, params as PtUnitParams, signal))
		}),
		async (params, signal) => ({ ...(await trainCpuNn(pool, params as NnUnitParams, signal)) }),
		pool
	);
	return { backend: 'wasm', vendor: 'cpu', architecture: `${pool.threads} threads` };
}

/** What computes a unit of `template`, or why nothing may. */
function runner(template: TemplateRef): Run {
	if (template.id === 'program' && template.version === 1) {
		return async (params, signal) => {
			const { input } = params as ProgramUnitParams;
			const output = await programs.run(template.sha256, fromBase64(input), signal);
			return { output: toBase64(output) };
		};
	}
	const kernel = kernels?.get(`${template.id}@${template.version}`);
	if (!kernel) {
		throw new Error(`template ${template.id} v${template.version} is not available`);
	}
	if (kernel.sha256 !== template.sha256) {
		throw new Error(`template ${template.id} hash mismatch; refusing to run`);
	}
	return kernel.run;
}

self.onmessage = async (event: MessageEvent<ComputeRequest>) => {
	const req = event.data;
	let run: AbortController | undefined;
	if (req.kind === 'abort') {
		for (const controller of current) controller.abort();
		return;
	}
	try {
		if (req.kind === 'init') {
			post({ kind: 'reply', id: req.id, ok: true, value: await init(req.backend) });
			return;
		}
		const compute = runner(req.template);
		const controller = new AbortController();
		current.add(controller);
		run = controller;
		const started = performance.now();
		const output = await compute(req.params, controller.signal);
		post({
			kind: 'reply',
			id: req.id,
			ok: true,
			value: { output, elapsed_ms: Math.round(performance.now() - started) }
		});
	} catch (e) {
		post({
			kind: 'reply',
			id: req.id,
			ok: false,
			error: e instanceof Error ? e.message : String(e),
			...(e instanceof UnfitError ? { unfit: true } : {})
		});
	} finally {
		if (run) current.delete(run);
	}
};
