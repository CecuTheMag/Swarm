import { describe, expect, it } from 'vitest';
import { cut, decodeUlaw, encodeUlaw, SAMPLE_RATE } from './speech.ts';

const S = SAMPLE_RATE;

/** `seconds` of a tone, silent in each `[from, to)` (seconds). */
function tone(seconds: number, silent: [number, number][] = []): Float32Array {
	const out = new Float32Array(seconds * S);
	for (let i = 0; i < out.length; i++) out[i] = 0.2 * Math.sin(i / 7);
	for (const [a, b] of silent) out.fill(0, a * S, b * S);
	return out;
}

describe('cutting a recording', () => {
	it('keeps a short one whole', () => {
		expect(cut(tone(12))).toEqual([{ start: 0, end: 12 * S }]);
	});

	it('cuts in a pause, never over 28 s, and loses no speech', () => {
		const pauses: [number, number][] = [
			[21, 21.5],
			[43, 43.5]
		];
		const sound = tone(60, pauses);
		const pieces = cut(sound);
		expect(pieces.length).toBe(3);
		for (const p of pieces) expect(p.end - p.start).toBeLessThanOrEqual(28 * S);
		expect(pieces[0].end / S).toBeGreaterThan(21);
		expect(pieces[1].start / S).toBeLessThan(21.5);
		// Whatever is left out is silence.
		const kept = new Uint8Array(sound.length);
		for (const p of pieces) kept.fill(1, p.start, p.end);
		let lost = 0;
		for (let i = 0; i < sound.length; i++) if (!kept[i]) lost = Math.max(lost, Math.abs(sound[i]));
		expect(lost).toBeLessThan(0.002);
	});

	it('cuts speech without a pause too, in pieces that follow each other', () => {
		const pieces = cut(tone(100));
		for (const p of pieces) expect(p.end - p.start).toBeLessThanOrEqual(28 * S);
		for (let i = 1; i < pieces.length; i++) expect(pieces[i].start).toBe(pieces[i - 1].end);
		expect(pieces.at(-1)!.end).toBe(100 * S);
	});

	it('leaves long silences out', () => {
		expect(cut(new Float32Array(90 * S))).toEqual([]);
		expect(cut(new Float32Array(0))).toEqual([]);
		const pieces = cut(tone(70, [[5, 65]]));
		const heard = pieces.reduce((sum, p) => sum + p.end - p.start, 0) / S;
		expect(heard).toBeLessThan(12);
		expect(pieces.at(-1)!.start / S).toBeGreaterThan(64);
	});
});

describe('μ-law', () => {
	it('gives known codes', () => {
		expect([...encodeUlaw(new Float32Array([0, 1, -1]))]).toEqual([0xff, 0x80, 0x00]);
	});

	it('keeps the sound within a few percent, and its own codes exactly', () => {
		const sound = tone(1);
		const back = decodeUlaw(encodeUlaw(sound));
		for (let i = 0; i < sound.length; i += 97) {
			expect(Math.abs(back[i] - sound[i])).toBeLessThan(0.004 + 0.04 * Math.abs(sound[i]));
		}
		const codes = Uint8Array.from({ length: 256 }, (_, i) => i).filter((c) => c !== 0x7f);
		expect(encodeUlaw(decodeUlaw(codes))).toEqual(codes);
	});
});
