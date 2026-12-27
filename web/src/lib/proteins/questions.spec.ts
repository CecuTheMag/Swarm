import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
import { loadDatabase, searchDatabase, type SwExports } from '#lib/sw.ts';
import animals from './animals.json';
import { known, letters, ownLetters, QUESTIONS, SETS, unpack, type SetId } from './questions.ts';

const read = async (path: string) =>
	new Uint8Array(await readFile(new URL(`../../../${path}`, import.meta.url)));
const sets = {
	animals: await unpack(await read('static/proteins/animals.fasta.gz')),
	human: await unpack(await read('static/proteins/human.fasta.gz'))
};
/** The kernel the devices run, built by the Vite config. */
const wasm = await read('../target/wasm32-unknown-unknown/release/kernels_wasm.wasm');
const question = (id: string) => QUESTIONS.find((q) => q.id === id)!;

/** The names a question's search finds, best first. */
async function answers(id: string): Promise<string[]> {
	const q = question(id);
	const { instance } = await WebAssembly.instantiate(wasm, {});
	const k = instance.exports as unknown as SwExports;
	const names = sets[q.set].match(/^>.*$/gm)!.map((l) => l.slice(1));
	const n = loadDatabase(k, new TextEncoder().encode(sets[q.set]), 'protein');
	const hits = searchDatabase(k, letters(q, sets.animals), 0, n, q.top);
	return hits.map((h) => names[h.target]);
}
const beasts = (names: string[]) => names.map((n) => known(n, true)?.animal);

describe('the prepared sets', () => {
	it('are as large as the page says, and within the limits of a search', () => {
		for (const id of Object.keys(SETS) as SetId[]) {
			const lines = sets[id].trimEnd().split('\n');
			expect(lines).toHaveLength(2 * SETS[id].proteins);
			const sequences = lines.filter((_, i) => i % 2 === 1);
			expect(sequences.reduce((n, s) => n + s.length, 0)).toBe(SETS[id].letters);
			expect(Math.max(...sequences.map((s) => s.length))).toBeLessThanOrEqual(100_000);
			expect(sets[id].length).toBeLessThan(16 << 20);
		}
	});

	it('name an animal for every protein, each once', () => {
		const names = sets.animals.match(/^>.*$/gm)!.map((l) => known(l.slice(1), false));
		expect(names).not.toContain(null);
		expect(new Set(names.map((n) => n!.latin)).size).toBe(Object.keys(animals).length);
		for (const place of [0, 1]) {
			const all = Object.values(animals).map((a) => a[place]);
			expect(new Set(all).size).toBe(all.length);
		}
		expect(known('P68871 Hemoglobin subunit beta (HBB)')).toBeNull();
		expect(known('моят белтък, constructor')).toBeNull();
	});
});

describe('the ready questions', () => {
	it('blood: haemoglobin beta, one letter apart', async () => {
		const [first] = await answers('blood');
		expect(first).toBe('P68871 Hemoglobin subunit beta (HBB)');
		const [ill, well] = [
			letters(question('blood'), sets.animals),
			letters(question('human'), sets.animals)
		];
		expect(well).toHaveLength(147);
		expect([...well].flatMap((l, i) => (l === ill[i] ? [] : [`${l}${i + 1}${ill[i]}`]))).toEqual([
			'E7V'
		]);
	}, 60_000);

	it('whale: itself, then whales and dolphins', async () => {
		const found = beasts(await answers('whale'));
		expect(found.slice(0, 2)).toEqual(['sperm whale', 'pygmy sperm whale']);
		const sea = ['fin whale', 'humpback whale', 'killer whale', 'bottlenose dolphin'];
		expect(found.slice(2, 8)).toEqual(expect.arrayContaining(sea));
	});

	it('human: the great apes come first, fish last', async () => {
		const found = beasts(await answers('human'));
		expect(found.slice(0, 4).sort()).toEqual(['bonobo', 'chimpanzee', 'gorilla', 'human']);
	});

	it('insulin: nothing but insulin, ours first', async () => {
		const found = await answers('insulin');
		expect(found.length).toBeGreaterThan(30);
		expect(found.every((n) => n.includes(' Insulin'))).toBe(true);
		expect(beasts(found)[0]).toBe('human');
	});
});

it('takes letters as people paste them, and says what is wrong', () => {
	expect(ownLetters('>sp|P1\nmvhltpeeks 10\r\nAVTALWGKV 20*')).toEqual({
		letters: 'MVHLTPEEKSAVTALWGKV'
	});
	const problem = (text: string) => {
		const r = ownLetters(text);
		return 'problem' in r ? r.problem : null;
	};
	expect(problem('')).toBe('Поставете буквите на белтъка.');
	expect(problem('>a\nMV\n>b\nMV')).toBe('Поставете само един белтък.');
	expect(problem('MVHЛTPEEKS')).toBe('„Л“ не е буква на аминокиселина.');
	expect(problem('MVHL')).toContain('поне 10');
	expect(problem('ACGTACGTACGTA')).toContain('ДНК');
	expect(problem('MV'.repeat(5_001))).toBe('Най-много 10000 букви, а са 10002.');
});
