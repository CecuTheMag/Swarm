import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
import vectors from '../../../../templates/sw/vectors.json';
import { loadDatabase, searchDatabase, type SwExports } from '#lib/sw.ts';

// The module the CPU threads run; the Vite config builds it before tests start.
const wasmPath = new URL(
	'../../../../target/wasm32-unknown-unknown/release/kernels_wasm.wasm',
	import.meta.url
);

async function kernels(): Promise<SwExports> {
	const { instance } = await WebAssembly.instantiate(await readFile(wasmPath), {});
	return instance.exports as unknown as SwExports;
}

const fasta = (seqs: string[]) =>
	new TextEncoder().encode(seqs.map((s, i) => `>s${i}\n${s}\n`).join(''));

describe('WebAssembly sequence alignment (spec 0024)', () => {
	it('gives every known answer from Biopython', async () => {
		const k = await kernels();
		expect(vectors.cases.length).toBeGreaterThan(70);
		for (const c of vectors.cases) {
			loadDatabase(k, fasta([c.target]), c.alphabet);
			const hits = searchDatabase(k, c.query, 0, 1, 1);
			if (c.score === 0) {
				expect(hits, c.note).toEqual([]);
				continue;
			}
			expect(hits[0].score, `${c.note}: ${c.query} / ${c.target}`).toBe(c.score);
			if ('query_end' in c && c.query_end !== undefined) {
				expect([hits[0].query_end, hits[0].target_end], c.note).toEqual([
					c.query_end,
					c.target_end
				]);
			}
		}
	});

	it('keeps the best hits of a range in order, the database loaded once', async () => {
		const k = await kernels();
		const n = loadDatabase(
			k,
			fasta(['TTTT', 'ACGTACGTAC', 'ACGTAC', 'GGGGGGGG', 'ACGTACGTAC', 'CGTA']),
			'dna'
		);
		expect(n).toBe(6);
		const hits = searchDatabase(k, 'ACGTACGTAC', 1, 6, 3);
		expect(hits.map((h) => h.target)).toEqual([1, 4, 2]);
		expect(hits[0]).toEqual({ target: 1, score: 20, query_end: 10, target_end: 10 });
		// A second search reuses the loaded database.
		expect(searchDatabase(k, 'GGGG', 0, 6, 1)[0].target).toBe(3);
		expect(() => searchDatabase(k, 'ACGT', 4, 9, 3)).toThrow(/outside/);
	});

	it('refuses a database that is not FASTA', async () => {
		const k = await kernels();
		expect(() => loadDatabase(k, new TextEncoder().encode('ACGT\n'), 'dna')).toThrow(/FASTA/);
		expect(() => loadDatabase(k, fasta(['ACGT']), 'rna')).toThrow(/alphabet/);
	});
});
