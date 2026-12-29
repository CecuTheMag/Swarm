import { describe, expect, it } from 'vitest';
import type { JobSummary } from '$web/lib/protocol/JobSummary';
import { type Form, jobBody, jobName, summary } from './jobs';

const form = (over: Partial<Form>): Form => ({
	kind: 'pi',
	size: 'normal',
	seed: 7,
	prompts: '',
	system: '',
	model: '',
	tasks: '',
	...over
});
const parse = {
	prompts: (t: string) => t.split('\n').filter((l) => l.trim()),
	code: (t: string) => (t.trim() ? [JSON.parse(t)] : []),
	pytest: (t: string) => (t.trim() ? [JSON.parse(t)] : [])
};

describe('jobBody', () => {
	it('builds the console’s bodies from a size', () => {
		expect(jobBody(form({}), false, parse)).toEqual({
			template: 'pi',
			params: { units: 64, samples_per_unit: 1 << 24, seed: 7 }
		});
		const pt = jobBody(form({ kind: 'pt', size: 'small' }), false, parse);
		expect(pt.params).toMatchObject({ width: 640, height: 360, tile: 64 });
		const nn = jobBody(form({ kind: 'nn' }), false, parse);
		expect(nn.params).toMatchObject({ dataset: 'mnist', hidden: [32, 64, 128], seeds: 2 });
	});

	it('asks two devices to agree on model work in a private network only', () => {
		const ai = jobBody(form({ kind: 'ai', prompts: 'Какво е π?\nКой е Вазов?' }), false, parse);
		expect(ai.quorum).toBe(2);
		expect((ai.params as { prompts: string[] }).prompts).toHaveLength(2);
		expect(jobBody(form({ kind: 'ai', prompts: 'x' }), true, parse).quorum).toBeUndefined();
	});

	it('refuses an empty list', () => {
		expect(() => jobBody(form({ kind: 'ai' }), false, parse)).toThrow('въпрос');
		expect(() => jobBody(form({ kind: 'code' }), false, parse)).toThrow('задача');
	});
});

describe('summary', () => {
	const job = (template: string, result: unknown): JobSummary => ({
		id: 'j',
		network_id: 'n',
		template,
		status: 'done',
		params: {},
		units_total: 1,
		units_done: 1,
		result: result as JobSummary['result'],
		error: null,
		quorum: 2,
		owner_network_id: null,
		created_at: 0,
		finished_at: 0,
		hidden: false,
		no_device: false
	});

	it('says each kind’s result in one line', () => {
		expect(summary(job('pi', { inside: 3, total: 1_000_000, pi: 3.14159 }))).toBe(
			'π ≈ 3,141590 от 1\u00a0000\u00a0000 точки'
		);
		expect(summary(job('pytest', { solved: 2, tasks: [{}, {}, {}] }))).toBe('2 от 3 задачи решени');
		expect(summary(job('pi', null))).toBeNull();
		expect(summary({ ...job('pi', null), error: 'boom' })).toBe('Не завърши: boom');
		expect(summary({ ...job('pi', null), error: 'cancelled' })).toBe('Спряна');
		expect(jobName(job('program', null))).toBe('Програма');
		expect(jobName(job('nn', null))).toBe('Невронна мрежа');
	});
});
