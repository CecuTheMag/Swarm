// The ready experiments (spec 0063): what each is about, its settings with their limits, and a
// table to begin with. The program that computes them keeps the same limits; a test asks both.
import { writeXlsx } from '#lib/files/xlsx.ts';
import { key, readTable } from '#lib/school/import.ts';

export interface Setting {
	key: string;
	label: string;
	unit: string;
	min: number;
	max: number;
	whole: boolean;
	/** What a new table has. */
	start: number;
}

export interface Experiment {
	id: string;
	name: string;
	subject: string;
	text: string;
	settings: Setting[];
	outputs: { key: string; label: string }[];
	curve: { title: string; x: string; y: string };
	/** The settings whose product says how long a run takes, and the most it may be. */
	work: number[];
	maxWork: number;
	/** The table to begin with: one setting from one value to another. */
	series: Series;
	/** The result the chart shows first. */
	show: number;
}

export interface Series {
	setting: number;
	from: number;
	to: number;
	count: number;
}

export const MAX_ROWS = 1000;

const setting = (
	key: string,
	label: string,
	unit: string,
	[min, max]: [number, number],
	start: number,
	whole = false
): Setting => ({ key, label, unit, min, max, whole, start });
const draw = setting('draw', 'Номер на опита', '', [1, 1_000_000], 1, true);

export const EXPERIMENTS: Experiment[] = [
	{
		id: 'epidemic',
		name: 'Епидемия',
		subject: 'Биология',
		text: 'Колко души се разболяват в един град и колко ваксинирани са достатъчни, за да спре болестта.',
		settings: [
			setting('people', 'Жители', '', [100, 100_000], 10_000, true),
			setting('contagion', 'Заразени от един болен', '', [0.1, 20], 3),
			setting('sickDays', 'Дни болест', '', [1, 60], 7),
			setting('vaccinated', 'Ваксинирани', '%', [0, 100], 0),
			setting('firstSick', 'Болни в началото', '', [1, 100], 5, true),
			setting('repeats', 'Повторения', '', [1, 1_000], 100, true),
			draw
		],
		outputs: [
			{ key: 'everSick', label: 'Боледували, % от жителите' },
			{ key: 'peak', label: 'Най-много болни в един ден, %' },
			{ key: 'peakDay', label: 'Ден с най-много болни' },
			{ key: 'diedOut', label: 'Затихнала в началото, % от повторенията' }
		],
		curve: { title: 'Болни по дни', x: 'Ден', y: 'Болни, % от жителите' },
		work: [0, 5],
		maxWork: 20_000_000,
		series: { setting: 3, from: 0, to: 95, count: 20 },
		show: 0
	},
	{
		id: 'pendulum',
		name: 'Махало',
		subject: 'Физика',
		text: 'Зависи ли периодът от ъгъла, от който пускаме махалото? При малки ъгли почти не, при големи много.',
		settings: [
			setting('length', 'Дължина', 'm', [0.05, 100], 1),
			setting('angle', 'Начален ъгъл', '°', [1, 179], 10),
			setting('gravity', 'Земно ускорение', 'm/s²', [0.1, 30], 9.81),
			setting('damping', 'Съпротивление', '1/s', [0, 5], 0),
			setting('seconds', 'Време', 's', [1, 300], 20)
		],
		outputs: [
			{ key: 'period', label: 'Период, s' },
			{ key: 'smallPeriod', label: 'Период по формулата за малки ъгли, s' },
			{ key: 'difference', label: 'Разлика, %' },
			{ key: 'angleLeft', label: 'Ъгъл при последното връщане, °' }
		],
		curve: { title: 'Ъгъл във времето', x: 'Време, s', y: 'Ъгъл, °' },
		work: [4],
		maxWork: 300,
		series: { setting: 1, from: 5, to: 175, count: 35 },
		show: 0
	},
	{
		id: 'particles',
		name: 'Брауново движение',
		subject: 'Физика и химия',
		text: 'Колко далеч стигат малки топчета в течност, блъскани от молекулите ѝ, и прав ли е Айнщайн.',
		settings: [
			setting('radius', 'Радиус на топчето', 'nm', [1, 10_000], 500),
			setting('temperature', 'Температура', '°C', [0, 100], 20),
			setting('viscosity', 'Вискозитет', 'mPa·s', [0.1, 10_000], 1),
			setting('seconds', 'Време', 's', [0.1, 3_600], 60),
			setting('particles', 'Брой топчета', '', [10, 100_000], 10_000, true),
			draw
		],
		outputs: [
			{ key: 'distance', label: 'Средно разстояние, µm' },
			{ key: 'measured', label: 'Коефициент на дифузия от опита, µm²/s' },
			{ key: 'expected', label: 'Коефициент по формулата на Айнщайн, µm²/s' },
			{ key: 'difference', label: 'Разлика, %' }
		],
		curve: {
			title: 'Как се отдалечават',
			x: 'Време, s',
			y: 'Среден квадрат на разстоянието, µm²'
		},
		work: [4],
		maxWork: 100_000,
		series: { setting: 0, from: 100, to: 2_000, count: 20 },
		show: 0
	},
	{
		id: 'ising',
		name: 'Магнит',
		subject: 'Физика',
		text: 'Защо магнитът губи силата си, когато се нагрее: моделът на Изинг и внезапната промяна около 2,27.',
		settings: [
			setting('temperature', 'Температура', '', [0.1, 10], 2),
			setting('field', 'Външно поле', '', [-5, 5], 0),
			setting('side', 'Страна на квадрата', '', [4, 200], 40, true),
			setting('rounds', 'Обиколки', '', [10, 100_000], 5_000, true),
			draw
		],
		outputs: [
			{ key: 'magnetisation', label: 'Намагнитеност (от 0 до 1)' },
			{ key: 'energy', label: 'Енергия на едно магнитче' },
			{ key: 'heat', label: 'Топлинен капацитет' }
		],
		curve: { title: 'Намагнитеност по обиколки', x: 'Обиколка', y: 'Намагнитеност' },
		work: [2, 2, 3],
		maxWork: 200_000_000,
		series: { setting: 0, from: 1, to: 4, count: 31 },
		show: 0
	},
	{
		id: 'savings',
		name: 'Спестяване',
		subject: 'Икономика',
		text: 'Какво става с пари, заделяни всеки месец, когато доходността не е сигурна. Модел за час, не съвет.',
		settings: [
			setting('monthly', 'Месечна вноска', '€', [1, 1_000_000], 50),
			setting('years', 'Години', '', [1, 60], 20, true),
			setting('yearly', 'Средна доходност за година', '%', [-20, 50], 5),
			setting('swing', 'Колебание на доходността', '%', [0, 100], 15),
			setting('inflation', 'Инфлация', '%', [0, 50], 2),
			setting('futures', 'Възможни бъдещета', '', [100, 100_000], 10_000, true),
			draw
		],
		outputs: [
			{ key: 'paid', label: 'Внесени, €' },
			{ key: 'middle', label: 'По средата, в днешни €' },
			{ key: 'bad', label: 'При лош късмет (1 от 10), в днешни €' },
			{ key: 'good', label: 'При добър късмет (1 от 10), в днешни €' },
			{ key: 'below', label: 'Случаи с по-малко от внесеното, %' }
		],
		curve: { title: 'Среден резултат по години', x: 'Година', y: 'В днешни €' },
		work: [1, 5],
		maxWork: 1_000_000,
		series: { setting: 1, from: 1, to: 40, count: 40 },
		show: 1
	}
];

/** A setting's name with its unit, as a column says it. */
export const heading = (s: Setting) => (s.unit === '' ? s.label : `${s.label}, ${s.unit}`);

/** A number as a cell of the table has it, with a decimal comma or point. */
export function parseNumber(text: string): number | null {
	const t = text.replace(/[\s\u00a0]/g, '').replace(',', '.');
	return /^[-+]?(\d+\.?\d*|\.\d+)(e[-+]?\d+)?$/i.test(t) ? Number(t) : null;
}

const shown = (n: number) => n.toLocaleString('bg-BG');

/** What is wrong with a row, or null: the same limits the program keeps. */
export function rowProblem(e: Experiment, cells: string[]): string | null {
	const values: number[] = [];
	for (const [i, s] of e.settings.entries()) {
		const v = parseNumber(cells[i] ?? '');
		if (v === null) {
			return (cells[i] ?? '').trim() === ''
				? `„${s.label}“ е празно`
				: `„${s.label}“ не е число: „${cells[i].trim()}“`;
		}
		if (v < s.min || v > s.max) return `„${s.label}“ е от ${shown(s.min)} до ${shown(s.max)}`;
		if (s.whole && !Number.isInteger(v)) return `„${s.label}“ е цяло число`;
		values.push(v);
	}
	if (e.work.reduce((n, i) => n * values[i], 1) > e.maxWork) {
		const names = [...new Set(e.work)].map((i) => `„${e.settings[i].label}“`).join(' и ');
		return `опитът ще продължи твърде дълго; намалете ${names}`;
	}
	return null;
}

/** Every row's problem, with its number in the table. */
export const problems = (e: Experiment, rows: string[][]) =>
	rows.flatMap((cells, i) => {
		const why = rowProblem(e, cells);
		return why === null ? [] : [{ row: i + 1, why }];
	});

/** Rows that change one setting in equal steps; the others are as in `like`. */
export function fill(e: Experiment, series: Series, like?: string[]): string[][] {
	const s = e.settings[series.setting];
	const count = Math.min(Math.max(Math.trunc(series.count) || 1, 1), MAX_ROWS);
	const values = Array.from({ length: count }, (_, i) => {
		const v = series.from + ((series.to - series.from) * i) / Math.max(count - 1, 1);
		// Without the tails of binary fractions: 0.3, not 0.30000000000000004.
		return s.whole ? Math.round(v) : Number(v.toPrecision(8));
	});
	// Whole numbers too near each other come out the same.
	return [...new Set(values)].map((v) =>
		e.settings.map((other, i) => String(i === series.setting ? v : (like?.[i] ?? other.start)))
	);
}

/** A row as the program reads it. */
export const rowText = (e: Experiment, cells: string[]) =>
	[e.id, ...cells.slice(0, e.settings.length).map((c) => parseNumber(c))].join(';');

/** The table as a workbook, to be filled in and brought back. */
export const tableXlsx = (e: Experiment, rows: string[][]) =>
	writeXlsx([
		{
			name: e.name,
			rows: [e.settings.map(heading), ...rows.map((r) => r.map((c) => parseNumber(c) ?? c))]
		}
	]);

/** The rows of a file with this experiment's columns, in any order; or why it has none. */
export async function readRows(
	e: Experiment,
	bytes: Uint8Array<ArrayBuffer>
): Promise<{ rows: string[][] } | { errors: string[] }> {
	/** A column goes by its name, with or without the unit. */
	const place = (fields: string[], s: Setting) =>
		fields.findIndex((f) => key(f) === key(heading(s)) || key(f) === key(s.label));
	const table = await readTable(
		bytes,
		(head) => head !== undefined && place(head.fields, e.settings[0]) >= 0
	);
	if ('errors' in table) return table;
	const [head, ...body] = table.rows;
	if (!head) return { errors: ['Файлът е празен. Изберете друг.'] };
	const at = e.settings.map((s) => place(head.fields, s));
	const missing = e.settings.filter((_, i) => at[i] < 0).map((s) => `„${heading(s)}“`);
	if (missing.length > 0) {
		return {
			errors: [`Липсват колони ${missing.join(', ')}. Изтеглете таблицата, за да ги видите.`]
		};
	}
	if (body.length === 0)
		return {
			errors: ['Под заглавията няма попълнени редове. Попълнете поне един и изберете файла отново.']
		};
	if (body.length > MAX_ROWS)
		return { errors: [`Най-много ${MAX_ROWS} реда, а са ${body.length}.`] };
	const rows = body.map((r) => at.map((i) => (r.fields[i] ?? '').trim()));
	const errors = body.flatMap((r, i) => {
		const why = rowProblem(e, rows[i]);
		return why === null ? [] : [`Ред ${r.line}: ${why}.`];
	});
	return errors.length > 0 ? { errors } : { rows };
}
