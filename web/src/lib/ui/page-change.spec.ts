import { describe, expect, it, vi } from 'vitest';
import { crossFade } from './page-change.ts';

describe('a page change', () => {
	it('happens as the fade begins, and the fade waits for the new page', async () => {
		let arrived!: () => void;
		const complete = new Promise<void>((r) => (arrived = r));
		let faded = false;
		await crossFade((update) => void update().then(() => (faded = true)), complete);
		expect(faded).toBe(false);
		arrived();
		await vi.waitFor(() => expect(faded).toBe(true));
	});

	it('does not wait for a fade that never begins', async () => {
		await expect(crossFade(() => {}, Promise.resolve(), 10)).resolves.toBeUndefined();
	});
});
