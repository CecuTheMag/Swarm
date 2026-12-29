import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { toBase64 } from '#lib/bytes.ts';
import { readXlsx, writeXlsx } from '#lib/files/xlsx.ts';
import { runUnit } from '#lib/program/abi.ts';
import {
	EXPERIMENTS,
	fill,
	heading,
	MAX_ROWS,
	parseNumber,
	problems,
	readRows,
	rowProblem,
	rowText,
	tableXlsx,
	type Experiment
} from './experiments';
import { readResults, resultsXlsx, varying } from './results';

const by = (id: string) => EXPERIMENTS.find((e) => e.id === id)!;
/** A table's row with some settings changed. */
const row = (e: Experiment, change: Record<string, string> = {}) =>
	e.settings.map((s) => change[s.key] ?? String(s.start));

// The module the site carries, which the Vite config has just built.
const module = new WebAssembly.Module(
	readFileSync(
		new URL('../../../../target/wasm32-unknown-unknown/release/experiments.wasm', import.meta.url)
	)
);
const run = (text: string) => runUnit(module, new TextEncoder().encode(text));
const json = async (text: string) => JSON.parse(new TextDecoder().decode(await run(text)));

describe('the program and the page', () => {
	it('know the same experiments, settings and limits', async () => {
		expect(await json('?')).toEqual(
			EXPERIMENTS.map((e) => ({
				id: e.id,
				settings: e.settings.map(({ key, min, max, whole }) => ({ key, min, max, whole })),
				outputs: e.outputs.map((o) => o.key),
				work: e.work,
				maxWork: e.maxWork
			}))
		);
	});

	it('refuse the same rows', async () => {
		const ising = by('ising');
		const wrong: Record<string, string>[] = [
			{ temperature: '0' },
			{ side: '40.5' },
			{ side: '200', rounds: '20000' }
		];
		for (const change of wrong) {
			const cells = row(ising, change);
			expect(rowProblem(ising, cells)).not.toBeNull();
			expect(await json(rowText(ising, cells))).toHaveProperty('error');
		}
	});

	it('compute every table the page begins with', async () => {
		for (const e of EXPERIMENTS) {
			const rows = fill(e, e.series);
			expect(rows).toHaveLength(e.series.count);
			expect(problems(e, rows)).toEqual([]);
			// The two ends and the middle: all of them would be the devices' work.
			const picked = [rows[0], rows[Math.floor(rows.length / 2)], rows.at(-1)!];
			const outputs = await Promise.all(picked.map((r) => run(rowText(e, r))));
			const results = readResults(outputs.map(toBase64));
			expect(results.failed).toEqual([]);
			expect(results.experiment).toBe(e);
			expect(results.runs[1].in).toEqual(picked[1].map(Number));
			expect(varying(results.runs, e)).toEqual([e.series.setting]);
			expect(results.runs.every((r) => r.out[e.show] !== null)).toBe(true);
		}
	}, 30_000);
});

describe('the table', () => {
	it('fills a series in equal steps, without the tails of fractions', () => {
		const e = by('pendulum');
		const rows = fill(e, { setting: 0, from: 0.1, to: 0.5, count: 5 }, row(e, { angle: '30' }));
		expect(rows.map((r) => r[0])).toEqual(['0.1', '0.2', '0.3', '0.4', '0.5']);
		expect(rows.every((r) => r[1] === '30')).toBe(true);
		// Whole settings give each number once, and no table is longer than allowed.
		expect(fill(by('ising'), { setting: 2, from: 4, to: 6, count: 9 })).toHaveLength(3);
		expect(fill(e, { setting: 0, from: 1, to: 2, count: 1e6 })).toHaveLength(MAX_ROWS);
	});

	it('reads numbers as people write them', () => {
		expect(['2,27', ' 10 000 ', '-0.5', '1e3', '.5'].map(parseNumber)).toEqual([
			2.27, 10_000, -0.5, 1000, 0.5
		]);
		expect(['', 'много', '1,2,3', '5 %', 'NaN', '0x10'].map(parseNumber)).toEqual(
			Array(6).fill(null)
		);
	});

	it('says what is wrong with a row', () => {
		const e = by('ising');
		expect(rowProblem(e, row(e))).toBeNull();
		expect(rowProblem(e, row(e, { field: '' }))).toBe('„Външно поле“ е празно');
		expect(rowProblem(e, row(e, { field: 'силно' }))).toBe('„Външно поле“ не е число: „силно“');
		expect(rowProblem(e, row(e, { field: '6' }))).toBe('„Външно поле“ е от -5 до 5');
		expect(rowProblem(e, row(e, { side: '8,5' }))).toBe('„Страна на квадрата“ е цяло число');
		expect(rowProblem(e, row(e, { side: '200', rounds: '20000' }))).toContain(
			'намалете „Страна на квадрата“ и „Обиколки“'
		);
	});
});

describe('Excel', () => {
	it('gives back the table it was given', async () => {
		for (const e of EXPERIMENTS) {
			const rows = fill(e, e.series);
			expect(await readRows(e, tableXlsx(e, rows))).toEqual({ rows });
		}
	});

	it('takes columns in any order, by name with or without the unit', async () => {
		const e = by('pendulum');
		const file = writeXlsx([
			{
				name: 'Лист1',
				rows: [
					['Време', 'Съпротивление', 'земно ускорение', 'Начален ъгъл, °', 'Дължина', 'Бележка'],
					[20, 0, 9.81, 45, '1,5', 'моята']
				]
			}
		]);
		expect(await readRows(e, file)).toEqual({ rows: [['1,5', '45', '9.81', '0', '20']] });
	});

	it('names what is wrong by the row in the file', async () => {
		const e = by('ising');
		const head = e.settings.map(heading);
		const read = (rows: (string | number)[][]) => readRows(e, writeXlsx([{ name: 'Лист1', rows }]));
		expect(await read([head, [2, 0, 40, 100, 1], [99, 0, 40, 100, 1]])).toEqual({
			errors: ['Ред 3: „Температура“ е от 0,1 до 10.']
		});
		expect(await read([head.slice(0, 4), [2, 0, 40, 100]])).toEqual({
			errors: ['Липсват колони „Номер на опита“. Изтеглете таблицата, за да ги видите.']
		});
		expect(await read([head])).toEqual({
			errors: ['Под заглавията няма попълнени редове. Попълнете поне един и изберете файла отново.']
		});
		const many = Array.from({ length: MAX_ROWS + 1 }, () => [2, 0, 40, 100, 1]);
		expect(await read([head, ...many])).toHaveProperty(
			'errors.0',
			'Най-много 1000 реда, а са 1001.'
		);
	});

	it('holds every result as a number', async () => {
		const e = by('pendulum');
		const texts = ['5', '90'].map((angle) => rowText(e, row(e, { angle })));
		const { runs } = readResults((await Promise.all(texts.map(run))).map(toBase64));
		const [all, course] = await readXlsx(resultsXlsx(e, runs, runs[1]));
		expect(all.rows[0].fields.slice(0, 3)).toEqual(['Ред', 'Дължина, m', 'Начален ъгъл, °']);
		expect(all.rows[2].fields.slice(0, 3)).toEqual(['2', '1', '90']);
		expect(Number(all.rows[2].fields[6])).toBeCloseTo(2.3678, 3);
		expect(course.name).toBe('Ход на ред 2');
		expect(course.rows[1].fields).toEqual(['0', '90']);
	});
});

it('counts rows without a result, and does not wait for those not there yet', () => {
	const bytes = (text: string) => toBase64(new TextEncoder().encode(text));
	expect(readResults([null, bytes('{"error":"no"}'), bytes('not JSON')])).toEqual({
		experiment: null,
		runs: [],
		failed: [2, 3]
	});
});
