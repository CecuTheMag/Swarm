import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

// Spec 0050: every video of the guide is there in both languages, short and light.

/** The length of an MP4 in seconds, from its movie header (version 0). */
function seconds(mp4: Buffer): number {
	const at = mp4.indexOf('mvhd') + 4;
	expect(mp4[at]).toBe(0);
	return mp4.readUInt32BE(at + 16) / mp4.readUInt32BE(at + 12);
}

describe('the videos of the guide', () => {
	const guide = readFileSync('src/routes/guide/+page.svelte', 'utf8');
	const names = [...guide.matchAll(/<HowTo name="(\w+)"/g)].map((m) => m[1]);
	it('are three', () => expect(names).toEqual(['add', 'timetable', 'recording']));
	for (const name of names) {
		for (const lang of ['bg', 'en']) {
			it(`${name}.${lang}`, () => {
				const mp4 = readFileSync(`static/videos/${name}.${lang}.mp4`);
				expect(mp4.length).toBeLessThan(4_000_000);
				expect(seconds(mp4)).toBeGreaterThan(10);
				expect(seconds(mp4)).toBeLessThan(60);
				// Its index comes first, so it plays while it loads.
				expect(mp4.indexOf('moov')).toBeLessThan(mp4.indexOf('mdat'));
				expect(readFileSync(`static/videos/${name}.${lang}.jpg`).length).toBeLessThan(400_000);
			});
		}
	}
});
