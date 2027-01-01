import { afterEach, describe, expect, it, vi } from 'vitest';
import { sha256OfBytes } from '#lib/bytes.ts';
import { keptBlobs } from './blobs.ts';

const text = (i: number) => new TextEncoder().encode(`database ${i}`);
const hashes = await Promise.all([0, 1, 2, 3, 4].map((i) => sha256OfBytes(text(i))));

function serve(status = 200) {
	const asked: number[] = [];
	vi.stubGlobal('fetch', async (path: string) => {
		const i = hashes.findIndex((h) => path === `/api/blobs/${h}.json`);
		asked.push(i);
		return new Response(text(i), { status });
	});
	return asked;
}

describe('kept downloads', () => {
	afterEach(() => vi.unstubAllGlobals());

	it('downloads each once, and lets go of the one not used for longest', async () => {
		const asked = serve();
		const blob = keptBlobs('database');
		for (const i of [0, 1, 2, 3]) expect(await blob(hashes[i])).toEqual(text(i));
		await blob(hashes[0]);
		expect(asked).toEqual([0, 1, 2, 3]);
		// A fifth takes the place of 1, not of 0, which was just used.
		await blob(hashes[4]);
		await blob(hashes[0]);
		await blob(hashes[1]);
		expect(asked).toEqual([0, 1, 2, 3, 4, 1]);
	});

	it('tries a failed download again', async () => {
		serve(503);
		const blob = keptBlobs('school');
		await expect(blob(hashes[0])).rejects.toThrow('could not download the school: 503');
		serve();
		expect(await blob(hashes[0])).toEqual(text(0));
	});

	it('refuses what does not match its hash', async () => {
		vi.stubGlobal('fetch', async () => new Response('something else'));
		await expect(keptBlobs('database')(hashes[0])).rejects.toThrow('hash mismatch');
	});
});
