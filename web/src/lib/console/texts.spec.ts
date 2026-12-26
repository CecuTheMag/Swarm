import { describe, expect, it } from 'vitest';
import { EXAMPLE_TEXTS, pieces, splitTexts, TEXT_TASKS } from './texts.ts';

describe('texts', () => {
	it('are separated by empty lines, not by every new line', () => {
		expect(splitTexts('първи\nред\n\n  \nвтори\n')).toEqual(['първи\nред', 'втори']);
		expect(splitTexts(' \n\n')).toEqual([]);
		expect(splitTexts(EXAMPLE_TEXTS)).toHaveLength(2);
	});

	it('too long for the model are cut after a sentence, and nothing is lost', () => {
		const sentence = 'Това е едно изречение с няколко думи. ';
		const text = sentence.repeat(50).trim();
		const cut = pieces(text, 300);
		expect(cut.length).toBeGreaterThan(5);
		expect(cut.every((p) => p.length <= 300 && p.endsWith('.'))).toBe(true);
		expect(cut.join(' ')).toBe(text);
		expect(pieces('кратък', 300)).toEqual(['кратък']);
	});

	it('without sentences or even spaces are cut too', () => {
		expect(pieces('дума '.repeat(100), 101).every((p) => /^(дума ?)+$/.test(p))).toBe(true);
		expect(pieces('а'.repeat(250), 100).map((p) => p.length)).toEqual([100, 100, 50]);
	});

	it('fit the server: 8 KB for a prompt, 512 tokens for an answer', () => {
		for (const t of TEXT_TASKS) {
			expect(new TextEncoder().encode('ж'.repeat(t.piece)).length).toBeLessThanOrEqual(8192);
			expect(t.tokens).toBeLessThanOrEqual(512);
		}
	});
});
