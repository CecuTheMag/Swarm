// Sequence alignment on the GPU (spec 0024, phase 2): templates/sw/sw.wgsl, one workgroup
// per database sequence, as the agent runs it (crates/agent/src/gpu/sw.rs). The database
// is read and encoded by the Rust kernel compiled to WebAssembly, so the letters are
// exactly the CPU's. Checked against the template's known answers before it is used.

import { kernelsWasmUrl, swShader as shaderSource, swVectorsText } from '#lib/templates.ts';
import { alphabetCode, loadDatabase, selectHits, type SwGpuExports } from '#lib/sw.ts';
import type { SwHit } from '#lib/protocol/SwHit.ts';
import type { SwUnitOutput } from '#lib/protocol/SwUnitOutput.ts';
import type { SwUnitParams } from '#lib/protocol/SwUnitParams.ts';

export { shaderSource };

/** Query rows per dispatch: the workgroup's threads, one row each. */
const ROWS_PER_DISPATCH = 64;
/** Sequences per dispatch: one workgroup each. */
const MAX_WORKGROUPS = 65_535;
/** Columns of a batch's edge buffer (16 bytes each). */
const EDGE_LETTERS = 4 << 20;

export interface SwKernel {
	/** One unit, `fasta` being the database the unit names (checked by its hash). */
	run(p: SwUnitParams, fasta: Uint8Array, signal?: AbortSignal): Promise<SwUnitOutput>;
}

type Best = { score: number; queryEnd: number; targetEnd: number };

/**
 * Compiles the kernel and checks it on every known answer; throws if the GPU gets any
 * of them wrong, so the caller keeps alignment on the CPU.
 */
export async function createSwKernel(device: GPUDevice): Promise<SwKernel> {
	const { instance } = await WebAssembly.instantiate(
		await (await fetch(kernelsWasmUrl)).arrayBuffer(),
		{}
	);
	const k = instance.exports as unknown as SwGpuExports;
	const module = device.createShaderModule({ code: shaderSource, label: 'sw' });
	const pipeline = device.createComputePipeline({
		layout: 'auto',
		compute: { module, entryPoint: 'main' },
		label: 'sw'
	});
	const paramsBuffer = device.createBuffer({
		size: 32,
		usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST
	});
	const storage = GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST;
	const upload = (data: Uint32Array | Int32Array) => {
		const buffer = device.createBuffer({
			size: Math.max(16, Math.ceil(data.byteLength / 4) * 4),
			usage: storage
		});
		device.queue.writeBuffer(buffer, 0, data);
		return buffer;
	};

	// One unit at a time: the module's buffers are shared between the steps of a run.
	let queue: Promise<unknown> = Promise.resolve();
	let loaded = '';

	/** The best cell of the query against each of sequences first..last of the database. */
	async function bests(
		alphabet: string,
		query: string,
		first: number,
		last: number,
		signal?: AbortSignal
	): Promise<Best[]> {
		const code = alphabetCode(alphabet);
		const letters = k.sw_table_of(code);
		const table = new Int32Array(k.memory.buffer, k.sw_table(), letters * letters).slice();
		const gaps = k.sw_gaps(code);
		const open = Math.floor(gaps / 65536);
		const extend = gaps % 65536;
		const q = new TextEncoder().encode(query);
		new Uint8Array(k.memory.buffer, k.sw_query(q.length), q.length).set(q);
		const qWords = k.sw_pack_query();
		if (qWords < 0) throw new Error('no database loaded');
		const queryWords = new Uint32Array(k.memory.buffer, k.sw_words(), qWords).slice();
		const n = q.length;
		if (n === 0) throw new Error('an empty query');

		// The lengths, to cut the range into batches.
		if (k.sw_pack(first, last) < 0) throw new Error('the unit is outside the database');
		const allSpans = new Uint32Array(k.memory.buffer, k.sw_spans(), (last - first) * 4).slice();
		const matrixBuffer = upload(table);
		const queryBuffer = upload(queryWords);
		const out: Best[] = [];
		try {
			let at = first;
			while (at < last) {
				let end = at;
				let letterCount = 0;
				while (end < last) {
					const len = allSpans[(end - first) * 4 + 1];
					if (end > at && (end - at === MAX_WORKGROUPS || letterCount + len > EDGE_LETTERS)) {
						break;
					}
					letterCount += len;
					end++;
				}
				const count = end - at;
				const words = k.sw_pack(at, end);
				const spans = new Uint32Array(k.memory.buffer, k.sw_spans(), count * 4).slice();
				const codes = new Uint32Array(k.memory.buffer, k.sw_words(), words).slice();
				const codesBuffer = upload(codes);
				const spansBuffer = upload(spans);
				const edge = device.createBuffer({
					size: Math.max(16, letterCount * 16),
					usage: GPUBufferUsage.STORAGE
				});
				const state = device.createBuffer({
					size: Math.max(16, count * 12),
					usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC
				});
				const read = device.createBuffer({
					size: Math.max(16, count * 12),
					usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST
				});
				try {
					const bindGroup = device.createBindGroup({
						layout: pipeline.getBindGroupLayout(0),
						entries: [
							paramsBuffer,
							matrixBuffer,
							queryBuffer,
							codesBuffer,
							spansBuffer,
							edge,
							state
						].map((buffer, binding) => ({ binding, resource: { buffer } }))
					});
					let flip = 0;
					for (let row = 0; row < n; row += ROWS_PER_DISPATCH) {
						signal?.throwIfAborted();
						// Queue operations execute in submission order: each dispatch sees
						// the parameters written just before it.
						device.queue.writeBuffer(
							paramsBuffer,
							0,
							new Uint32Array([n, row, open, extend, letters, flip, 0, 0])
						);
						const encoder = device.createCommandEncoder();
						const pass = encoder.beginComputePass();
						pass.setPipeline(pipeline);
						pass.setBindGroup(0, bindGroup);
						pass.dispatchWorkgroups(count);
						pass.end();
						device.queue.submit([encoder.finish()]);
						// One block at a time keeps the GPU available to the rest of the system.
						await device.queue.onSubmittedWorkDone();
						flip = 1 - flip;
					}
					const encoder = device.createCommandEncoder();
					encoder.copyBufferToBuffer(state, 0, read, 0, count * 12);
					device.queue.submit([encoder.finish()]);
					await read.mapAsync(GPUMapMode.READ);
					const s = new Uint32Array(read.getMappedRange().slice(0, count * 12));
					read.unmap();
					for (let i = 0; i < count; i++) {
						out.push({ score: s[i * 3], queryEnd: s[i * 3 + 1], targetEnd: s[i * 3 + 2] });
					}
				} finally {
					for (const b of [codesBuffer, spansBuffer, edge, state, read]) b.destroy();
				}
				at = end;
			}
		} finally {
			matrixBuffer.destroy();
			queryBuffer.destroy();
		}
		return out;
	}

	function exclusive<T>(task: () => Promise<T>): Promise<T> {
		const result = queue.then(task, task);
		queue = result.catch(() => undefined);
		return result;
	}

	// Every known answer, exactly, before any unit.
	const vectors = JSON.parse(swVectorsText) as {
		cases: {
			alphabet: string;
			note: string;
			query: string;
			target: string;
			score: number;
			query_end?: number;
			target_end?: number;
		}[];
	};
	for (const c of vectors.cases) {
		loadDatabase(k, new TextEncoder().encode(`>t\n${c.target}\n`), c.alphabet);
		const [got] = await bests(c.alphabet, c.query, 0, 1);
		const endsOk =
			c.query_end === undefined || (got.queryEnd === c.query_end && got.targetEnd === c.target_end);
		if (got.score !== c.score || !endsOk) {
			throw new Error(`the GPU's alignment differs on "${c.note}"`);
		}
	}

	return {
		run: (p, fasta, signal) =>
			exclusive(async () => {
				const key = `${p.database}/${p.alphabet}`;
				if (loaded !== key) {
					loaded = '';
					loadDatabase(k, fasta, p.alphabet);
					loaded = key;
				}
				const found = await bests(p.alphabet, p.sequence, p.first, p.last, signal);
				const hits: SwHit[] = found.map((b, i) => ({
					target: p.first + i,
					score: b.score,
					query_end: b.queryEnd,
					target_end: b.targetEnd
				}));
				return { hits: selectHits(hits, p.top) };
			})
	};
}
