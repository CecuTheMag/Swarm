// Sequence alignment (spec 0024): the Rust kernel compiled to WebAssembly, as the CPU
// threads and the tests run it.

import type { SwHit } from '#lib/protocol/SwHit.ts';

export interface SwExports {
	memory: WebAssembly.Memory;
	sw_database(len: number): number;
	sw_load(alphabet: number): number;
	sw_query(len: number): number;
	sw_search(first: number, last: number, top: number): number;
	sw_hits(): number;
}

/** What the GPU kernel's host needs from the module: Rust's own encoding and packing. */
export interface SwGpuExports extends SwExports {
	sw_pack(first: number, last: number): number;
	sw_spans(): number;
	sw_words(): number;
	sw_pack_query(): number;
	sw_table_of(alphabet: number): number;
	sw_table(): number;
	sw_gaps(alphabet: number): number;
}

/** Higher score first, then the lower sequence index (kernels::sw::hit_order). */
export function hitOrder(a: SwHit, b: SwHit): number {
	return b.score - a.score || a.target - b.target;
}

/** The best `top` hits that score above 0, in hitOrder (kernels::sw::select). */
export function selectHits(hits: SwHit[], top: number): SwHit[] {
	return hits
		.filter((h) => h.score > 0)
		.sort(hitOrder)
		.slice(0, top);
}

const ALPHABETS: Record<string, number> = { dna: 0, protein: 1 };

/** The code the module takes for an alphabet. */
export function alphabetCode(alphabet: string): number {
	const code = ALPHABETS[alphabet];
	if (code === undefined) throw new Error(`unknown alphabet ${alphabet}`);
	return code;
}

/** Reads a database (FASTA bytes) into the module, which keeps it between searches. */
export function loadDatabase(k: SwExports, fasta: Uint8Array, alphabet: string): number {
	// Each call may grow the module's memory, which replaces its buffer: the buffer is
	// read only after the call that returns the pointer.
	const at = k.sw_database(fasta.length);
	new Uint8Array(k.memory.buffer, at, fasta.length).set(fasta);
	const n = k.sw_load(alphabetCode(alphabet));
	if (n < 0) throw new Error('the database is not FASTA');
	return n;
}

/** One unit: the query against sequences `first..last` of the loaded database. */
export function searchDatabase(
	k: SwExports,
	query: string,
	first: number,
	last: number,
	top: number
): SwHit[] {
	const letters = new TextEncoder().encode(query);
	const at = k.sw_query(letters.length);
	new Uint8Array(k.memory.buffer, at, letters.length).set(letters);
	const n = k.sw_search(first, last, top);
	if (n < 0) throw new Error('the unit is outside the database');
	const words = new Uint32Array(k.memory.buffer, k.sw_hits(), n * 4);
	const hits: SwHit[] = [];
	for (let i = 0; i < n; i++) {
		hits.push({
			target: words[i * 4],
			score: words[i * 4 + 1],
			query_end: words[i * 4 + 2],
			target_end: words[i * 4 + 3]
		});
	}
	return hits;
}

/** Queries from FASTA text (`>name` then letters); text without a header is one query. */
export function parseQueries(text: string): { name: string; sequence: string }[] {
	const out: { name: string; sequence: string }[] = [];
	for (const raw of text.split(/\r?\n/)) {
		const line = raw.trim();
		if (!line || line.startsWith(';')) continue;
		if (line.startsWith('>')) {
			out.push({ name: line.slice(1).trim().slice(0, 200), sequence: '' });
		} else {
			if (out.length === 0) out.push({ name: 'заявка', sequence: '' });
			out[out.length - 1].sequence += line.replace(/\s+/g, '');
		}
	}
	return out.filter((q) => q.sequence.length > 0);
}

/** One block of an alignment's three rows, with the positions its rows start at. */
export interface AlignmentBlock {
	queryStart: number;
	query: string;
	middle: string;
	target: string;
	targetStart: number;
	queryEnd: number;
	targetEnd: number;
}

/** The rows in blocks of `width` columns, each row numbered as in the sequences. */
export function alignmentBlocks(
	a: {
		query_row: string;
		middle: string;
		target_row: string;
		query_start: number;
		target_start: number;
	},
	width = 60
): AlignmentBlock[] {
	const blocks: AlignmentBlock[] = [];
	let q = a.query_start;
	let t = a.target_start;
	for (let at = 0; at < a.query_row.length; at += width) {
		const query = a.query_row.slice(at, at + width);
		const target = a.target_row.slice(at, at + width);
		const letters = (row: string) => row.replace(/-/g, '').length;
		const block = {
			queryStart: q,
			query,
			middle: a.middle.slice(at, at + width),
			target,
			targetStart: t,
			queryEnd: q + letters(query) - 1,
			targetEnd: t + letters(target) - 1
		};
		blocks.push(block);
		q += letters(query);
		t += letters(target);
	}
	return blocks;
}

/** An alignment as fixed-width text: each block's three rows, the middle one's marks exactly
 *  between the letters they compare. */
export function alignmentText(
	a: Parameters<typeof alignmentBlocks>[0],
	query: string,
	target: string
): string {
	const wide = Math.max(query.length, target.length);
	const row = (name: string, start: number) => `${name.padEnd(wide)} ${String(start).padStart(6)} `;
	return alignmentBlocks(a)
		.map((b) =>
			[
				`${row(query, b.queryStart)}${b.query} ${b.queryEnd}`,
				`${' '.repeat(wide + 8)}${b.middle}`,
				`${row(target, b.targetStart)}${b.target} ${b.targetEnd}`
			].join('\n')
		)
		.join('\n\n');
}
