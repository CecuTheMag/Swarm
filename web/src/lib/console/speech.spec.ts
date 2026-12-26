import { describe, expect, it } from 'vitest';
import { clock, transcriptSrt, transcriptText } from './speech.ts';

const said = [
	{ chunk: { start_ms: 0, ms: 21_500 }, text: ' Добро утро. ' },
	{ chunk: { start_ms: 21_500, ms: 20_000 }, text: null },
	{ chunk: { start_ms: 3_725_040, ms: 1_000 }, text: 'Край.' }
];

describe('a transcript', () => {
	it('names moments as people do', () => {
		expect([0, 63_000, 3_725_040].map(clock)).toEqual(['0:00', '1:03', '1:02:05']);
	});
	it('is saved as text, a gap where nothing is known yet', () => {
		expect(transcriptText(said)).toBe('Добро утро.\n[…]\nКрай.\n');
	});
	it('is saved as subtitles', () => {
		expect(transcriptSrt(said)).toBe(
			'1\n00:00:00,000 --> 00:00:21,500\nДобро утро.\n\n2\n01:02:05,040 --> 01:02:06,040\nКрай.\n'
		);
	});
});
