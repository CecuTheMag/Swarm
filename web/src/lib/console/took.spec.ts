import { describe, expect, it } from 'vitest';
import { writeDocx } from '#lib/files/docx.ts';
import { unzip } from '#lib/files/zip.ts';
import type { Effort } from '#lib/protocol/Effort.ts';
import type { TeamRun } from '#lib/protocol/TeamRun.ts';
import { teamReport } from './team-report.ts';
import { usualMs } from './teams.ts';
import { elapsedMs, spanText } from './took.ts';

const effort: Effort = {
	complete: true,
	parts: 4,
	answers: 8,
	work_ms: 125_000,
	started_at: 1_000,
	last_at: 60_000,
	finished_at: null,
	computers: 2,
	by_computer: []
};
const run = {
	id: 'r',
	network_id: 'n',
	model: 'm',
	goal: 'Сбор <на> числа',
	status: 'done',
	steps: [],
	created_at: 0,
	finished_at: 90_000,
	result: {
		module: 'def f():\n    return 1\n',
		solved: false,
		passed: 1,
		total: 2,
		failures: [{ name: 'test_f', outcome: 'fail', message: 'expected 2' }],
		repaired: true,
		parts: [
			{
				name: 'f',
				wave: 1,
				written_by: 'King',
				checked_by: ['A', 'B'],
				passed: 1,
				total: 1,
				rewritten: false
			}
		],
		computers: 3
	}
} as TeamRun;

describe('what it took', () => {
	it('is said in the units a person would use', () => {
		expect([400, 42_000, 60_000, 185_000, 7_200_000, 7_800_000, 7_190_000].map(spanText)).toEqual([
			'под секунда',
			'42 с',
			'1 мин',
			'3 мин 5 с',
			'2 ч',
			'2 ч 10 мин',
			'2 ч'
		]);
	});

	it('counts to the latest answer, then to the end', () => {
		expect(elapsedMs(effort)).toBe(59_000);
		expect(elapsedMs({ ...effort, finished_at: 61_000 })).toBe(60_000);
		expect(elapsedMs({ ...effort, started_at: null })).toBeNull();
	});

	it('knows the usual time only from finished runs', () => {
		expect(usualMs([])).toBeNull();
		expect(usualMs([{ ...run, status: 'failed' }])).toBeNull();
		expect(usualMs([run, { ...run, finished_at: 30_000 }, { ...run, finished_at: 200_000 }])).toBe(
			90_000
		);
	});

	it('the report says honestly that the module does not pass, and keeps the code', async () => {
		const text = teamReport(run, effort, 'Училище');
		expect(text.map((p) => p.text).join('\n')).toContain('минава 1 от 2 теста и не е готов');
		expect(text.find((p) => p.style === 'Code')?.text).toBe(run.result!.module);
		const files = await unzip(writeDocx(text), (path) => path === 'word/document.xml');
		const body = files.get('word/document.xml');
		expect(body).toContain('Сбор &lt;на&gt; числа');
		expect(body).toContain('w:val="Code"');
	});
});
