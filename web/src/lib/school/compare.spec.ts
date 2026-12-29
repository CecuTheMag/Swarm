// The school's own timetable read from its spreadsheet (spec 0061).
import { describe, expect, it } from 'vitest';
import { csv, placeAll, timetableXlsx } from '#lib/console/timetable.ts';
import { readXlsx, writeXlsx, type Sheet } from '#lib/files/xlsx.ts';
import type { TtCost } from '#lib/protocol/TtCost.ts';
import type { TtSchool } from '#lib/protocol/TtSchool.ts';
import { compared, comparisonXlsx, readTimetable, timetableForm } from './compare.ts';

const who = (name: string) => ({ name, unavailable: [] });
const school: TtSchool = {
	name: 'Малко училище',
	days: 2,
	periods: 4,
	teachers: [who('Иванов'), who('Мария Иванова'), who('Петров, Г.')],
	classes: [who('8А'), who('8Б')],
	rooms: [{ name: 'Салон' }],
	lessons: [
		{ class: 0, teacher: 0, subject: 'Математика', per_week: 2, max_per_day: 1 },
		{ class: 0, teacher: 1, subject: 'Английски', per_week: 1, max_per_day: 1 },
		{ class: 0, teacher: 2, subject: 'Английски', per_week: 1, max_per_day: 1 },
		{ class: 1, teacher: 2, subject: 'Физическо', per_week: 2, room: 0, max_per_day: 1 }
	]
};
/** The slots of each lesson, in order: hours of one lesson are the same. */
const byLesson = (s: TtSchool, slots: number[]) => {
	let from = 0;
	return s.lessons.map((l) => slots.slice(from, (from += l.per_week)).sort((a, b) => a - b));
};
const sheet = (...rows: Sheet['rows']) => writeXlsx([{ name: 'Лист', rows }]);
const text = (s: string) => new TextEncoder().encode(s);
async function errorsOf(bytes: Uint8Array<ArrayBuffer>): Promise<string[]> {
	const read = await readTimetable(bytes, school);
	return 'errors' in read ? read.errors : [];
}

/** The timetable every wrong one below is made from. */
const GRID = (): Sheet['rows'] => [
	['Ден', 'Час', '8А', '8Б'],
	['Понеделник', 1, 'Математика', ''],
	['', 2, 'Английски\nМария Иванова', 'физическо'],
	['', 3, 'Английски\nПетров, Г.', ''],
	['Вт', '1.', ' математика ', ''],
	['', 4, '', 'Физическо\nПетров, Г., Салон']
];

describe('a school’s own timetable', () => {
	it('is read from a table of classes, as people fill it', async () => {
		expect(await readTimetable(sheet(...GRID()), school)).toEqual({ slots: [0, 4, 1, 2, 1, 7] });
	});

	it('is read back from both sheets and the CSV of our own export', async () => {
		let seed = 7;
		const random = (n: number) => (seed = (seed * 48_271) % 2_147_483_647) % n;
		for (let round = 0; round < 60; round++) {
			// No class in two places at once, as in the timetables a table can show.
			const free = school.classes.map(() => Array.from({ length: 8 }, (_, i) => i));
			const slots = school.lessons.flatMap((l) =>
				Array.from(
					{ length: l.per_week },
					() => free[l.class].splice(random(free[l.class].length), 1)[0]
				)
			);
			const placed = placeAll(school, slots);
			const book = timetableXlsx(school, placed);
			const sheets = await readXlsx(book);
			const list = writeXlsx([
				{
					name: 'Списък',
					rows: sheets.find((s) => s.rows[0].fields[2] === 'Паралелка')!.rows.map((r) => r.fields)
				}
			]);
			for (const bytes of [book, list, text(csv(placed))]) {
				const read = await readTimetable(bytes, school);
				if ('errors' in read) throw new Error(read.errors.join('\n'));
				expect(byLesson(school, read.slots)).toEqual(byLesson(school, slots));
			}
		}
	});

	it('is not compared while anything in it does not fit the plan', async () => {
		const with_ = (row: number, column: number, value: string | number) => {
			const rows = GRID();
			rows[row][column] = value;
			return sheet(...rows);
		};
		expect(await errorsOf(with_(1, 2, ''))).toEqual([
			'8А Математика (Иванов): в плана са 2 часа седмично, а във файла 1.'
		]);
		expect(await errorsOf(with_(1, 3, 'Физическо'))).toEqual([
			'8Б Физическо (Петров, Г.): в плана са 2 часа седмично, а във файла 3.'
		]);
		expect((await errorsOf(with_(1, 2, 'Химия')))[0]).toBe(
			'8А в понеделник, 1. час: „Химия“ го няма в учебния план на 8А.'
		);
		expect((await errorsOf(with_(2, 2, 'Английски')))[0]).toBe(
			'8А в понеделник, 2. час: 8А има „Английски“ с повече от един учител. Допишете кой.'
		);
		expect((await errorsOf(with_(0, 3, '9В')))[0]).toBe('Няма паралелка „9В“ в учебния план.');
		expect((await errorsOf(with_(0, 3, '8а')))[0]).toBe('Паралелка „8а“ е в две колони.');
		expect((await errorsOf(with_(4, 0, 'Петък')))[0]).toBe(
			'Ред 5: „Петък“ не е ден от седмицата на училището.'
		);
		expect((await errorsOf(with_(1, 1, 5)))[0]).toBe('Ред 2: „5“ не е час от 1 до 4.');
		expect(await errorsOf(sheet(['Нещо', 'друго'], ['1', '2']))).toEqual([
			'Ред 1: първият ред трябва да има колони „Ден“ и „Час“.'
		]);
		expect(await errorsOf(text(''))).toEqual(['Файлът е празен. Изберете друг.']);
		expect(
			(await errorsOf(text('Ден;Час;Паралелка;Предмет;Учител\nПн;1;8А;Математика;Петров, Г.\n')))[0]
		).toBe('Ред 2: 8А Математика е с Петров, Г., а в учебния план е с Иванов.');
	});

	it('starts from a table that has the classes, the periods and the plan', async () => {
		const [form, plan] = await readXlsx(timetableForm(school));
		expect(form.rows.map((r) => r.fields.slice(0, 2).join(' '))).toEqual([
			'Ден Час',
			...['Понеделник', 'Вторник'].flatMap((d) => [1, 2, 3, 4].map((p) => `${d} ${p}`))
		]);
		expect(form.rows[0].fields.slice(2)).toEqual(['8А', '8Б']);
		expect(plan.rows).toHaveLength(1 + school.lessons.length);
		// Empty, it says what is missing and compares nothing.
		expect(await errorsOf(timetableForm(school))).toHaveLength(school.lessons.length);
	});

	it('is set beside ours rule by rule, without the pins', async () => {
		const cost = (soft: number, b: Partial<TtCost['breakdown']>): TtCost => ({
			total: soft,
			hard: 0,
			soft,
			breakdown: {
				clashes: 0,
				unavailable: 0,
				pins_moved: 0,
				class_excess: 0,
				class_gaps: 0,
				late_starts: 0,
				subject_excess: 0,
				teacher_excess: 0,
				teacher_gaps: 0,
				class_overload: 0,
				doubles_off: 0,
				teacher_days: 0,
				...b
			}
		});
		const theirs = cost(210, { class_gaps: 2, teacher_gaps: 2, pins_moved: 3 });
		const ours = cost(5, { teacher_gaps: 1 });
		expect(compared(theirs, ours).map((l) => [l.label, l.theirs, l.ours])).toEqual([
			['прозорци за учениците', 2, 0],
			['прозорци за учителите', 2, 1]
		]);
		const [saved] = await readXlsx(comparisonXlsx(school.name, '27.12.2026 г.', theirs, ours));
		expect(saved.rows.map((r) => r.fields)).toEqual([
			['Малко училище, 27.12.2026 г.', 'Досегашното', 'Новото'],
			['прозорци за учениците', '2', '0'],
			['прозорци за учителите', '2', '1'],
			['точки за неудобства (най-доброто е 0)', '210', '5']
		]);
	});
});
