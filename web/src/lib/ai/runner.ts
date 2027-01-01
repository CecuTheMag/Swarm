// Runs language-model units (spec 0017) in the compute worker: a whole small model from
// the catalog, on the GPU (WebGPU) or the CPU (WebAssembly), decoding greedily so two
// honest devices compute the same tokens. transformers.js and its runtime load only when
// the first such unit arrives. Speech units (spec 0036) run a whole Whisper the same way.

import ortWasmUrl from 'onnxruntime-web/ort-wasm-simd-threaded.asyncify.wasm?url';
import ortMjsUrl from 'onnxruntime-web/ort-wasm-simd-threaded.asyncify.mjs?url';
import { MODELS_PATH, verifiedFetch } from './files.ts';
import { assertCheck, UnfitError } from './check.ts';
import { withRoom } from './room.ts';
import type { AiCatalog } from '#lib/protocol/AiCatalog.ts';
import type { AiModel } from '#lib/protocol/AiModel.ts';
import type { AiUnitOutput } from '#lib/protocol/AiUnitOutput.ts';
import type { AiUnitParams } from '#lib/protocol/AiUnitParams.ts';
import type { AsrCatalog } from '#lib/protocol/AsrCatalog.ts';
import type { AsrModel } from '#lib/protocol/AsrModel.ts';
import type { AsrUnitParams } from '#lib/protocol/AsrUnitParams.ts';

type Transformers = typeof import('@huggingface/transformers');
type Loaded = {
	tokenizer: Awaited<ReturnType<Transformers['AutoTokenizer']['from_pretrained']>>;
	model: Awaited<ReturnType<Transformers['AutoModelForCausalLM']['from_pretrained']>>;
};
type Listening = {
	tokenizer: Loaded['tokenizer'];
	processor: Awaited<ReturnType<Transformers['AutoProcessor']['from_pretrained']>>;
	model: Awaited<ReturnType<Transformers['WhisperForConditionalGeneration']['from_pretrained']>>;
};
type Asked = { prompt: string; system?: string | null; max_new_tokens: number };

export interface AiRunner {
	run(params: AiUnitParams, signal: AbortSignal): Promise<AiUnitOutput>;
	/** What `sound` (16 kHz mono) says, by a speech model. */
	transcribe(
		params: AsrUnitParams,
		sound: Float32Array,
		signal: AbortSignal
	): Promise<AiUnitOutput>;
}

/** What `onFile` reports: where each model file came from, for the measurements. */
export type FileSource = (path: string, from: 'cache' | 'network', bytes: number) => void;

/** What a device does before its first answer: downloads the model, then prepares it. */
export type ModelLoading = { loaded: number; total: number } | 'preparing';

export function createAiRunner(
	catalog: AiCatalog,
	speech: { catalog: AsrCatalog; check: () => Promise<Float32Array> },
	device: 'webgpu' | 'wasm',
	onLoading?: (state: ModelLoading | null) => void,
	onFile?: FileSource
): AiRunner {
	let transformers: Promise<Transformers> | undefined;
	const models = new Map<string, Promise<Loaded>>();
	const listeners = new Map<string, Promise<Listening>>();
	let gpu: Promise<GPUDevice> | undefined;
	let held: GPUDevice | undefined;

	// The runtime's own GPU device, without the `subgroups` feature: on the Adreno 642L its
	// subgroup kernels hang the GPU (docs/measurements.md). Every device runs the same
	// kernels this way, so honest devices also part less often.
	const gpuDevice = () =>
		(gpu ??= (async () => {
			const adapter = await navigator.gpu?.requestAdapter();
			if (!adapter) throw new Error('no WebGPU adapter for the model');
			// The runtime asks for the adapter's limits when it makes its own device.
			const requiredLimits: Record<string, number> = {};
			for (const key in adapter.limits) {
				const value = (adapter.limits as unknown as Record<string, unknown>)[key];
				if (typeof value === 'number') requiredLimits[key] = value;
			}
			const device = await adapter.requestDevice({
				requiredFeatures: adapter.features.has('shader-f16') ? ['shader-f16'] : [],
				requiredLimits
			});
			// A lost device takes the models on it along; the next unit loads them again.
			void device.lost.then(() => {
				if (held !== device) return;
				gpu = held = undefined;
				models.clear();
				listeners.clear();
			});
			held = device;
			return device;
		})().catch((e) => {
			gpu = undefined;
			throw e;
		}));

	const sessionOptions = async () =>
		device === 'webgpu'
			? {
					// The fused kernels of higher levels compute wrong tokens on the Adreno
					// 642L once the model decodes one token at a time.
					graphOptimizationLevel: 'basic',
					executionProviders: [{ name: 'webgpu', device: await gpuDevice() }]
				}
			: undefined;

	const runtime = () =>
		(transformers ??= import('@huggingface/transformers').then((t) => {
			const { env } = t;
			// Only this site's catalog files, checked by their hashes; never Hugging Face.
			env.allowRemoteModels = false;
			env.allowLocalModels = true;
			env.localModelPath = MODELS_PATH;
			env.useBrowserCache = false;
			// The runtime's own WebAssembly comes from this site too, loaded as a module
			// rather than a blob URL, which the Content-Security-Policy would refuse.
			env.useWasmCache = false;
			const onnx = env.backends.onnx as { wasm?: { wasmPaths?: unknown } };
			if (onnx.wasm) onnx.wasm.wasmPaths = { wasm: ortWasmUrl, mjs: ortMjsUrl };
			const files = { models: [...catalog.models, ...speech.catalog.models] };
			env.fetch = verifiedFetch(files, {
				fetch: (...args) => fetch(...args),
				caches: 'caches' in self ? self.caches : undefined,
				origin: self.location.origin,
				onFile,
				onDownload: (loaded, total) => onLoading?.(loaded < total ? { loaded, total } : 'preparing')
			});
			return t;
		}));

	/** One load per model, whoever asks first. */
	function once<T>(kept: Map<string, Promise<T>>, id: string, load: () => Promise<T>) {
		let loaded = kept.get(id);
		if (!loaded) {
			onLoading?.('preparing');
			loaded = load().finally(() => onLoading?.(null));
			// A failed load (a refused file, a lost GPU) is tried again with the next unit; a
			// device that computes the model wrongly keeps refusing it.
			loaded.catch((e) => {
				if (!(e instanceof UnfitError)) kept.delete(id);
			});
			kept.set(id, loaded);
		}
		return loaded;
	}

	/** Gives the GPU back everything the models took, the broken buffers included. */
	async function letGo() {
		const loaded = [...models.values(), ...listeners.values()];
		const device = held;
		gpu = held = undefined;
		models.clear();
		listeners.clear();
		for (const l of await Promise.allSettled(loaded)) {
			if (l.status === 'fulfilled') await l.value.model.dispose().catch(() => {});
		}
		device?.destroy();
	}

	// On the CPU several units compute at once, so nothing may be let go under them.
	const roomy = <T>(attempt: () => Promise<T>, signal: AbortSignal) =>
		device === 'webgpu' ? withRoom(attempt, letGo, signal) : attempt();

	const load = (model: AiModel) =>
		once(models, model.id, async () => {
			const t = await runtime();
			const tokenizer = await t.AutoTokenizer.from_pretrained(model.id);
			const lm = await t.AutoModelForCausalLM.from_pretrained(model.id, {
				dtype: model.dtype as 'fp32',
				device,
				session_options: (await sessionOptions()) as never
			});
			const loaded = { tokenizer, model: lm };
			const check = model.check;
			assertCheck(model.name, check, await generate(t, model, loaded, check));
			return loaded;
		});

	const listen = (model: AsrModel) =>
		once(listeners, model.id, async () => {
			const t = await runtime();
			const tokenizer = await t.AutoTokenizer.from_pretrained(model.id);
			const processor = await t.AutoProcessor.from_pretrained(model.id);
			const whisper = await t.WhisperForConditionalGeneration.from_pretrained(model.id, {
				dtype: model.dtype as Record<string, 'fp32'>,
				device,
				session_options: (await sessionOptions()) as never
			});
			const loaded = { tokenizer, processor, model: whisper };
			const { language } = model.check;
			assertCheck(model.name, model.check, await hear(t, loaded, language, await speech.check()));
			return loaded;
		});

	return {
		async run(p, signal) {
			const model = catalog.models.find((m) => m.id === p.model);
			if (!model) throw new Error(`model ${p.model} is not in the catalog`);
			signal.throwIfAborted();
			const t = await runtime();
			const answer = await roomy(async () => {
				const loaded = await load(model);
				signal.throwIfAborted();
				return generate(t, model, loaded, p, signal);
			}, signal);
			signal.throwIfAborted();
			return answer;
		},
		async transcribe(p, sound, signal) {
			const model = speech.catalog.models.find((m) => m.id === p.model);
			if (!model) throw new Error(`model ${p.model} is not in the catalog`);
			signal.throwIfAborted();
			const t = await runtime();
			const heard = await roomy(async () => {
				const loaded = await listen(model);
				signal.throwIfAborted();
				return hear(t, loaded, p.language, sound, p.terms, signal);
			}, signal);
			signal.throwIfAborted();
			return heard;
		}
	};
}

/** What Whisper's decoder holds, the prompt included. */
const DECODER_TOKENS = 448;
/** The names and terms a recording's owner wrote (spec 0060) may take this many of them;
 * thirty seconds of quick speech fit in the rest. */
const MAX_TERM_TOKENS = 120;

/** What a piece of sound says: greedy decoding, with each token's margin. */
async function hear(
	t: Transformers,
	{ tokenizer, processor, model }: Listening,
	language: string,
	sound: Float32Array,
	terms?: string | null,
	signal?: AbortSignal
): Promise<AiUnitOutput> {
	const features = (await processor(sound)) as Record<string, unknown>;
	const { margins, options } = greedy(t, signal);
	const start = ['<|startoftranscript|>', `<|${language}|>`, '<|transcribe|>', '<|notimestamps|>'];
	// Terms go where Whisper expects what was said before: it then spells them that way.
	const before = terms
		? tokenizer.encode(` ${terms}`, { add_special_tokens: false }).slice(0, MAX_TERM_TOKENS)
		: [];
	const prompt = [
		...(before.length > 0 ? tokenizer.convert_tokens_to_ids(['<|startofprev|>']) : []),
		...before,
		...tokenizer.convert_tokens_to_ids(start)
	];
	const sequences = (await model.generate({
		...features,
		...options,
		...(before.length > 0 ? { decoder_input_ids: prompt } : { language, task: 'transcribe' }),
		max_new_tokens: DECODER_TOKENS - prompt.length
	} as unknown as Parameters<typeof model.generate>[0])) as { tolist(): bigint[][] };
	const all = sequences.tolist()[0].map(Number);
	// The prompt (language, task) comes back too; the rest was generated, a margin each.
	const tokens = all.slice(all.length - margins.length);
	return { text: tokenizer.decode(tokens, { skip_special_tokens: true }), tokens, margins };
}

/** Greedy decoding, with each token's margin over the runner-up. */
async function generate(
	t: Transformers,
	model: AiModel,
	{ tokenizer, model: lm }: Loaded,
	p: Asked,
	signal?: AbortSignal
): Promise<AiUnitOutput> {
	const inputs = model.chat
		? (tokenizer.apply_chat_template(
				[
					...(p.system ? [{ role: 'system', content: p.system }] : []),
					{ role: 'user', content: p.prompt }
				],
				{ add_generation_prompt: true, return_dict: true }
			) as Record<string, unknown>)
		: (tokenizer(p.system ? `${p.system}\n\n${p.prompt}` : p.prompt) as Record<string, unknown>);
	const promptLength = (inputs.input_ids as { dims: number[] }).dims.at(-1)!;
	const { margins, options } = greedy(t, signal);
	const sequences = (await lm.generate({
		...inputs,
		...options,
		max_new_tokens: p.max_new_tokens
	} as unknown as Parameters<typeof lm.generate>[0])) as { tolist(): bigint[][] };

	const tokens = sequences.tolist()[0].slice(promptLength).map(Number);
	const text = tokenizer.decode(tokens, { skip_special_tokens: true });
	return { text, tokens, margins: margins.slice(0, tokens.length) };
}

/** Options for greedy decoding that `signal` stops, and where the margins go. */
function greedy(t: Transformers, signal?: AbortSignal) {
	// For each generated token: the chosen logit minus the runner-up's.
	const margins: number[] = [];
	// The list passes each processor's return value on, so it returns the logits
	// unchanged (the bundled types say `void`).
	class Margins extends t.LogitsProcessor {
		_call(_ids: bigint[][], logits: InstanceType<Transformers['Tensor']>) {
			const scores = (logits as unknown as { data: Float32Array }[])[0].data;
			let best = -Infinity;
			let second = -Infinity;
			for (let i = 0; i < scores.length; i++) {
				const s = scores[i];
				if (s > best) {
					second = best;
					best = s;
				} else if (s > second) {
					second = s;
				}
			}
			// Overflowed arithmetic leaves no number to choose by: no answer, not a wrong one.
			if (!Number.isFinite(best)) throw new Error('the model overflowed on this device');
			margins.push(Number.isFinite(second) ? best - second : 0);
			return logits;
		}
	}
	// „Спри“ stops the generation after the token being computed.
	class Stop extends t.StoppingCriteria {
		_call(ids: number[][]) {
			return ids.map(() => signal?.aborted ?? false);
		}
	}
	const processors = new t.LogitsProcessorList();
	processors.push(new Margins());
	const criteria = new t.StoppingCriteriaList();
	criteria.push(new Stop());

	return {
		margins,
		options: {
			do_sample: false,
			num_beams: 1,
			repetition_penalty: 1,
			no_repeat_ngram_size: 0,
			logits_processor: processors,
			stopping_criteria: criteria
		}
	};
}
