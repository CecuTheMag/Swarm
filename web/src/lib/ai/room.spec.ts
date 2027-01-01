import { describe, expect, it, vi } from 'vitest';
import { UnfitError } from './check.ts';
import { withRoom } from './room.ts';

const broken = () =>
	new Error('failed to call OrtRun(). ERROR_CODE: 1, ERROR_MESSAGE: WebGPU validation failed.');
const going = new AbortController().signal;

describe('withRoom', () => {
	it('leaves a model that answers alone', async () => {
		const letGo = vi.fn(async () => {});
		expect(await withRoom(async () => 'answer', letGo, going)).toBe('answer');
		expect(letGo).not.toHaveBeenCalled();
	});

	it('lets go of the models and answers on the second try', async () => {
		const letGo = vi.fn(async () => {});
		const attempt = vi.fn(async () => 'answer').mockRejectedValueOnce(broken());
		expect(await withRoom(attempt, letGo, going)).toBe('answer');
		expect(letGo).toHaveBeenCalledOnce();
	});

	it('is unfit when the model fails with nothing else loaded, and holds nothing after', async () => {
		const letGo = vi.fn(async () => {});
		const attempt = vi.fn(() => Promise.reject(broken()));
		await expect(withRoom(attempt, letGo, going)).rejects.toBeInstanceOf(UnfitError);
		expect(attempt).toHaveBeenCalledTimes(2);
		expect(letGo).toHaveBeenCalledTimes(2);
	});

	it.each([new Error('could not download the sound: 404'), new UnfitError('WebGPU is wrong')])(
		'passes on what is not about room: %s',
		async (e) => {
			const letGo = vi.fn(async () => {});
			await expect(withRoom(() => Promise.reject(e), letGo, going)).rejects.toBe(e);
			expect(letGo).not.toHaveBeenCalled();
		}
	);

	it('does not start again what was stopped', async () => {
		const stop = new AbortController();
		const attempt = vi.fn(() => {
			stop.abort();
			return Promise.reject(broken());
		});
		await expect(withRoom(attempt, async () => {}, stop.signal)).rejects.toThrow('OrtRun');
		expect(attempt).toHaveBeenCalledOnce();
	});
});
