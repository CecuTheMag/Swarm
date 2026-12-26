import { describe, expect, it } from 'vitest';
import { howEnded, parseWatched } from './watch.svelte.ts';

describe('jobs waited for', () => {
	it('tells done from stopped and failed', () => {
		expect(howEnded({ status: 'queued', error: null })).toBeNull();
		expect(howEnded({ status: 'running', error: null })).toBeNull();
		expect(howEnded({ status: 'done', error: null })).toBe('done');
		expect(howEnded({ status: 'failed', error: 'cancelled' })).toBe('stopped');
		expect(howEnded({ status: 'failed', error: 'no device could' })).toBe('failed');
	});

	it('takes only what it wrote itself from the browser’s storage', () => {
		const good = { network: 'n', job: 'j', name: 'Разписание', path: '/app/n/n/jobs/j/timetable' };
		expect(parseWatched(JSON.stringify([good]))).toEqual([good]);
		for (const bad of [null, '', '{', '{}', 'null', '[null, 1, "x", {"job": "j"}]']) {
			expect(parseWatched(bad)).toEqual([]);
		}
		for (const path of [
			'//evil.test',
			'https://evil.test',
			'javascript:alert(1)',
			'/\\evil.test'
		]) {
			expect(parseWatched(JSON.stringify([{ ...good, path }]))).toEqual([]);
		}
	});
});
