// The timetable a school works by now, read from its spreadsheet and set beside one that was
// found (spec 0061). All of it in the browser: the file goes nowhere.

import { atSlot, DAY_NAMES, RULES } from '#lib/console/timetable.ts';
import { countOf } from '#lib/console/transcript.ts';
import { writeXlsx } from '#lib/files/xlsx.ts';
import type { TtCost } from '#lib/protocol/TtCost.ts';
import type { TtSchool } from '#lib/protocol/TtSchool.ts';
import type { CsvRow } from './csv.ts';
import { key, PLAN_SHEET, planRows, readTable } from './import.ts';

/** The columns, by the headers each is known by, whatever language the site is in. */
const COLUMNS = {
	day: ['ден', 'day'],
	period: ['час', 'час №', '№', 'period', 'hour'],
	class: ['паралелка', 'клас', 'class'],
	subject: ['предмет', 'subject'],
	teacher: ['учител', 'преподавател', 'teacher']
} as const;
type Column = keyof typeof COLUMNS;

const DAYS_READ = [
	'понеделник пн пон monday mo mon',
	'вторник вт вто tuesday tu tue',
	'сряда ср сря wednesday we wed',
	'четвъртък чт чет thursday th thu',
	'петък пт пет friday fr fri',
	'събота сб съб saturday sa sat',
	'неделя нд нед sunday su sun'
];

const columnOf = (head: CsvRow, c: Column) =>
	head.fields.findIndex((h) => (COLUMNS[c] as readonly string[]).includes(key(h)));

/** The first row names days and periods, as both forms of a timetable do. */
const isTimetable = (head: CsvRow | undefined) =>
	head !== undefined && columnOf(head, 'day') >= 0 && columnOf(head, 'period') >= 0;

export type Read = { slots: number[] } | { errors: string[] };

/** The timetable in a file someone picked, one slot per weekly hour of `school`. */
export async function readTimetable(
	bytes: Uint8Array<ArrayBuffer>,
	school: TtSchool
): Promise<Read> {
	const table = await readTable(bytes, isTimetable);
	return 'errors' in table ? table : slotsOf(table.rows, school);
}

/** The slots `rows` give each hour of the plan; or everything in them that does not fit it. */
export function slotsOf(rows: CsvRow[], school: TtSchool): Read {
	const [head, ...body] = rows;
	if (!head) return { errors: ['Файлът е празен. Изберете друг.'] };
	if (!isTimetable(head)) {
		return { errors: [`Ред ${head.line}: първият ред трябва да има колони „Ден“ и „Час“.`] };
	}
	const at = {
		day: columnOf(head, 'day'),
		period: columnOf(head, 'period'),
		class: columnOf(head, 'class'),
		subject: columnOf(head, 'subject'),
		teacher: columnOf(head, 'teacher')
	};
	const list = at.class >= 0 && at.subject >= 0;
	const classes = new Map(school.classes.map((c, i) => [key(c.name), i]));
	const errors: string[] = [];

	/** In the table form: the class of each column. */
	const columns = new Map<number, number>();
	if (!list) {
		head.fields.forEach((name, i) => {
			if (i === at.day || i === at.period || name.trim() === '') return;
			const found = classes.get(key(name));
			if (found === undefined) errors.push(`Няма паралелка „${name.trim()}“ в учебния план.`);
			else if ([...columns.values()].includes(found))
				errors.push(`Паралелка „${name.trim()}“ е в две колони.`);
			else columns.set(i, found);
		});
	}

	const placed: number[][] = school.lessons.map(() => []);
	const place = (where: string, klass: number, subject: string, teacher: string, slot: number) => {
		const name = school.classes[klass].name;
		const same = school.lessons.flatMap((l, i) =>
			l.class === klass && key(l.subject) === key(subject) ? [i] : []
		);
		if (same.length === 0) {
			errors.push(`${where}: „${subject.trim()}“ го няма в учебния план на ${name}.`);
			return;
		}
		// The longest name first: „Мария Иванова“ holds „Иванова“.
		const named = same
			.filter((i) => countOf(teacher, school.teachers[school.lessons[i].teacher].name) > 0)
			.sort((a, b) => teacherLength(school, b) - teacherLength(school, a));
		if (same.length > 1 && named.length === 0) {
			errors.push(
				`${where}: ${name} има „${subject.trim()}“ с повече от един учител. Допишете кой.`
			);
			return;
		}
		// In a cell of the table, what is not the teacher may be a room.
		if (list && teacher.trim() !== '' && named.length === 0) {
			const planned = school.teachers[school.lessons[same[0]].teacher].name;
			errors.push(
				`${where}: ${name} ${subject.trim()} е с ${teacher.trim()}, а в учебния план е с ${planned}.`
			);
			return;
		}
		placed[named[0] ?? same[0]].push(slot);
	};

	let day = '';
	for (const row of body) {
		const cell = (i: number) => (i < 0 ? '' : (row.fields[i] ?? ''));
		// A day written once for all its rows, as merged cells are saved.
		if (cell(at.day).trim() !== '') day = cell(at.day);
		const d = dayOf(day);
		const p = Number(/^\s*(\d{1,2})\s*\.?\s*(?:час)?\s*$/i.exec(cell(at.period))?.[1] ?? NaN) - 1;
		const filled = list
			? cell(at.class).trim() !== ''
			: [...columns.keys()].some((i) => cell(i).trim() !== '');
		if (!filled) continue;
		if (!(d >= 0 && d < school.days)) {
			errors.push(`Ред ${row.line}: „${day.trim()}“ не е ден от седмицата на училището.`);
			continue;
		}
		if (!(p >= 0 && p < school.periods)) {
			errors.push(
				`Ред ${row.line}: „${cell(at.period).trim()}“ не е час от 1 до ${school.periods}.`
			);
			continue;
		}
		const slot = d * school.periods + p;
		if (list) {
			const klass = classes.get(key(cell(at.class)));
			if (klass === undefined) {
				errors.push(`Ред ${row.line}: няма паралелка „${cell(at.class).trim()}“ в учебния план.`);
			} else place(`Ред ${row.line}`, klass, cell(at.subject), cell(at.teacher), slot);
			continue;
		}
		for (const [i, klass] of columns) {
			const [subject, ...rest] = cell(i)
				.trim()
				.split(/\s*\n\s*/);
			if (subject === '') continue;
			place(`${school.classes[klass].name} ${atSlot(d, p)}`, klass, subject, rest.join(' '), slot);
		}
	}

	school.lessons.forEach((l, i) => {
		if (placed[i].length === l.per_week) return;
		errors.push(
			`${school.classes[l.class].name} ${l.subject} (${school.teachers[l.teacher].name}): в плана са ${l.per_week} часа седмично, а във файла ${placed[i].length}.`
		);
	});
	if (errors.length > 0) return { errors };
	return { slots: placed.flat() };
}

const teacherLength = (school: TtSchool, lesson: number) =>
	school.teachers[school.lessons[lesson].teacher].name.length;

function dayOf(text: string): number {
	const t = key(text).replace(/\.$/, '');
	if (/^[1-7]$/.test(t)) return Number(t) - 1;
	return DAYS_READ.findIndex((names) => names.split(' ').includes(t));
}

/** A table to fill in: a column for each class, a row for each period, and the plan beside. */
export const timetableForm = (school: TtSchool): Uint8Array<ArrayBuffer> =>
	writeXlsx([
		{
			name: 'Разписание',
			widths: [13, 6, ...school.classes.map(() => 20)],
			rows: [
				['Ден', 'Час', ...school.classes.map((c) => c.name)],
				...Array.from({ length: school.days * school.periods }, (_, at) => [
					DAY_NAMES[Math.floor(at / school.periods)] ?? '',
					(at % school.periods) + 1
				])
			]
		},
		{ name: PLAN_SHEET, rows: planRows(school) }
	]);

/** One rule, broken so many times by each of the two. */
export interface Line {
	label: string;
	hard: boolean;
	theirs: number;
	ours: number;
}

/**
 * The rules either timetable breaks. Pins are left out: they say where hours of the found
 * one must be, and the school's own never knew them.
 */
export const compared = (theirs: TtCost, ours: TtCost): Line[] =>
	RULES.filter(([rule]) => rule !== 'pins_moved')
		.map(([rule, label, hard]) => ({
			label,
			hard,
			theirs: theirs.breakdown[rule],
			ours: ours.breakdown[rule]
		}))
		.filter((l) => l.theirs > 0 || l.ours > 0);

/** The comparison as a workbook to show someone. */
export const comparisonXlsx = (school: string, date: string, theirs: TtCost, ours: TtCost) =>
	writeXlsx([
		{
			name: 'Сравнение',
			widths: [56, 14, 14],
			rows: [
				[`${school}, ${date}`, 'Досегашното', 'Новото'],
				...compared(theirs, ours).map((l) => [l.label, l.theirs, l.ours]),
				[SCORE, theirs.soft, ours.soft]
			]
		}
	]);

/** What the weights of the rules that may be broken add up to. */
export const SCORE = 'точки за неудобства (най-доброто е 0)';
