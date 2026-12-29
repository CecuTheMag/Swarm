// A school from the plan a deputy director keeps in a spreadsheet (spec 0014): one row
// per class, subject and teacher. Classes, teachers and rooms come from the names.

import { DAY_SHORT } from '#lib/console/timetable.ts';
import type { TtSchool } from '#lib/protocol/TtSchool.ts';
import type { TtSlot } from '#lib/protocol/TtSlot.ts';
import { MAX_FILE, readXlsx, writeXlsx, type Sheet } from '#lib/files/xlsx.ts';
import { BadZip } from '#lib/files/zip.ts';
import { parseCsv, writeCsv, type CsvRow } from './csv.ts';
import {
	doublesProblem,
	MAX_PERIODS,
	MAX_ROOMS,
	setCount,
	setShift,
	setTeacherMost,
	shiftOf
} from './edit.ts';

/** The columns, and the headers each is known by (compared ignoring case and spaces). */
const COLUMNS = {
	class: ['паралелка', 'клас', 'class'],
	subject: ['предмет', 'subject'],
	teacher: ['учител', 'преподавател', 'teacher'],
	perWeek: ['часове седмично', 'часове', 'часа седмично', 'часа', 'lessons per week', 'hours'],
	maxPerDay: ['най-много на ден', 'на ден', 'at most per day', 'max per day'],
	room: ['стая', 'кабинет', 'room'],
	pinned: ['закрепени', 'закрепени часове', 'pinned'],
	doubles: ['блокове по 2 часа', 'блокове', 'блок часове', 'слети часове', 'double lessons']
} as const;
type Column = keyof typeof COLUMNS;
const REQUIRED: Column[] = ['class', 'subject', 'teacher', 'perWeek'];

/** The headers `exportPlan` writes and the import expects first. */
export const PLAN_HEADERS = [
	'Паралелка',
	'Предмет',
	'Учител',
	'Часове седмично',
	'Най-много на ден',
	'Стая',
	'Закрепени',
	'Блокове по 2 часа'
];

/** The sheets beside the plan (spec 0062), each optional: what they say, by other names too. */
const BESIDE = {
	week: {
		days: ['учебни дни', 'school days'],
		periods: ['часове на ден', 'lessons per day']
	},
	classes: {
		name: ['паралелка', 'клас', 'class'],
		from: ['от час', 'from lesson'],
		to: ['до час', 'to lesson'],
		max: ['най-много на ден', 'на ден', 'at most per day', 'max per day']
	},
	teachers: {
		name: ['учител', 'преподавател', 'teacher'],
		max: ['най-много на ден', 'на ден', 'at most per day', 'max per day'],
		days: ['най-много дни', 'дни', 'at most days', 'max days']
	},
	rooms: {
		name: ['стая', 'кабинет', 'room'],
		count: ['брой', 'how many']
	}
} as const;
/** The columns that tell one of those sheets from any other. */
const TOLD_BY = {
	week: ['days', 'periods'],
	classes: ['name', 'from'],
	teachers: ['name', 'days'],
	rooms: ['name', 'count']
};

export const DEFAULT_DAYS = 5;
export const DEFAULT_PERIODS = 7;

export type Imported = { school: TtSchool } | { errors: string[] };

/** A name as it is compared: whatever its case and spaces. */
export const key = (s: string) => s.trim().replace(/\s+/g, ' ').toLocaleLowerCase('bg');

/** Most hours of a subject a day, if the plan does not say: spread over the week. */
export const defaultMaxPerDay = (perWeek: number, days: number) =>
	Math.max(1, Math.ceil(perWeek / days));

function count(text: string, what: string, max: number): number | string {
	const t = text.trim();
	if (!/^\d+$/.test(t)) return `${what} трябва да е цяло число, а е „${text}“`;
	const n = Number(t);
	if (n < 1 || n > max) return `${what} трябва да е от 1 до ${max}, а е ${n}`;
	return n;
}

/** Pinned hours as a plan writes them (spec 0015): „Пн1 Ср3“, Monday's first period and
 * Wednesday's third. */
export const pinsText = (pins: TtSlot[] | undefined) =>
	(pins ?? []).map((s) => `${DAY_SHORT[s.day]}${s.period + 1}`).join(' ');

/** The days as a plan may name them, whatever language the site is in. */
const DAYS_READ = ['пн mo', 'вт tu', 'ср we', 'чт th', 'пт fr', 'сб sa', 'нд su'];
const PIN = /(пн|вт|ср|чт|пт|сб|нд|mo|tu|we|th|fr|sa|su)\.?\s*(\d{1,2})/g;

/** The pins `text` names, within the week and at most `perWeek`; or why it cannot be read. */
function pinsOf(text: string, perWeek: number, days: number, periods: number): TtSlot[] | string {
	const t = key(text);
	if (t.replace(PIN, '').replace(/[\s,;]+/g, '') !== '') {
		return `„Закрепени“ не се чете: „${text.trim()}“ (пример: Пн1 Ср3)`;
	}
	const pins: TtSlot[] = [];
	for (const [whole, day, period] of t.matchAll(PIN)) {
		const slot = {
			day: DAYS_READ.findIndex((names) => names.includes(day)),
			period: Number(period) - 1
		};
		const shown = whole.replace(/\s+/g, '');
		if (slot.day >= days || slot.period < 0 || slot.period >= periods) {
			return `закрепеният час „${shown}“ е извън седмицата`;
		}
		if (pins.some((s) => s.day === slot.day && s.period === slot.period)) {
			return `„${shown}“ е закрепен два пъти`;
		}
		pins.push(slot);
	}
	if (pins.length > perWeek) {
		return `закрепени са ${pins.length} часа, а седмично са ${perWeek}`;
	}
	return pins.sort((a, b) => a.day - b.day || a.period - b.period);
}

/**
 * The school a plan describes, with the week given; or every reason it cannot be read,
 * each with its line. Nothing is imported unless every row reads.
 */
export function importPlan(
	text: string,
	name: string,
	days = DEFAULT_DAYS,
	periods = DEFAULT_PERIODS
): Imported {
	try {
		return importRows(parseCsv(text), name, days, periods);
	} catch (e) {
		return { errors: [(e as Error).message] };
	}
}

/** The first row has the headers a plan needs. */
const isPlan = (head: CsvRow | undefined) =>
	head !== undefined &&
	REQUIRED.every((c) =>
		head.fields.some((h) => (COLUMNS[c] as readonly string[]).includes(key(h)))
	);

function importRows(rows: CsvRow[], name: string, days: number, periods: number): Imported {
	if (rows.length === 0) return { errors: ['Файлът е празен. Изберете друг.'] };
	const [head, ...body] = rows;
	const at: Partial<Record<Column, number>> = {};
	head.fields.forEach((h, i) => {
		const found = (Object.keys(COLUMNS) as Column[]).find((c) =>
			(COLUMNS[c] as readonly string[]).includes(key(h))
		);
		if (found && at[found] === undefined) at[found] = i;
	});
	const missing = REQUIRED.filter((c) => at[c] === undefined);
	if (missing.length > 0) {
		const names = missing.map((c) => `„${PLAN_HEADERS[REQUIRED.indexOf(c)]}“`);
		return {
			errors: [`Ред ${head.line}: липсват колони ${names.join(', ')}. Първият ред са заглавията.`]
		};
	}
	if (body.length === 0)
		return {
			errors: ['Под заглавията няма попълнени редове. Попълнете поне един и изберете файла отново.']
		};

	const school: TtSchool = {
		name,
		days,
		periods,
		teachers: [],
		classes: [],
		rooms: [],
		lessons: []
	};
	const index = {
		class: new Map<string, number>(),
		teacher: new Map<string, number>(),
		room: new Map<string, number>()
	};
	const intern = (kind: 'class' | 'teacher' | 'room', value: string) => {
		const k = key(value);
		let i = index[kind].get(k);
		if (i === undefined) {
			const v = value.trim().replace(/\s+/g, ' ');
			if (kind === 'class') i = school.classes.push({ name: v, unavailable: [] }) - 1;
			else if (kind === 'teacher') i = school.teachers.push({ name: v, unavailable: [] }) - 1;
			else i = school.rooms.push({ name: v }) - 1;
			index[kind].set(k, i);
		}
		return i;
	};
	const seen = new Map<string, number>();
	const errors: string[] = [];
	for (const row of body) {
		const cell = (c: Column) => (at[c] === undefined ? '' : (row.fields[at[c]!] ?? ''));
		const problems: string[] = [];
		for (const c of REQUIRED) {
			if (cell(c).trim() === '')
				problems.push(`празно поле „${PLAN_HEADERS[REQUIRED.indexOf(c)]}“`);
		}
		const tooLong = (['class', 'subject', 'teacher', 'room'] as Column[]).find(
			(c) => cell(c).trim().length > 80
		);
		if (tooLong) problems.push('име над 80 знака');
		const perWeek =
			cell('perWeek').trim() === ''
				? null
				: count(cell('perWeek'), 'часовете седмично', days * periods);
		if (typeof perWeek === 'string') problems.push(perWeek);
		const doublesText = cell('doubles').trim();
		const doubles =
			doublesText === '' ? null : /^\d+$/.test(doublesText) ? Number(doublesText) : NaN;
		const maxText = cell('maxPerDay');
		const maxPerDay =
			maxText.trim() === ''
				? Math.max(
						defaultMaxPerDay(typeof perWeek === 'number' ? perWeek : 1, days),
						doubles ? Math.min(2, periods) : 1
					)
				: count(maxText, 'най-много на ден', periods);
		if (typeof maxPerDay === 'string') problems.push(maxPerDay);
		if (doubles !== null && typeof perWeek === 'number' && typeof maxPerDay === 'number') {
			const why = doublesProblem(doubles, perWeek, maxPerDay, days);
			if (why) problems.push(why);
		}
		const pinned =
			typeof perWeek === 'number' ? pinsOf(cell('pinned'), perWeek, days, periods) : [];
		if (typeof pinned === 'string') problems.push(pinned);
		if (problems.length > 0) {
			errors.push(`Ред ${row.line}: ${problems.join('; ')}.`);
			continue;
		}
		const same = [key(cell('class')), key(cell('subject')), key(cell('teacher'))].join('\u0000');
		const earlier = seen.get(same);
		if (earlier !== undefined) {
			errors.push(`Ред ${row.line}: повтаря ред ${earlier} (същите паралелка, предмет и учител).`);
			continue;
		}
		seen.set(same, row.line);
		const room = cell('room').trim();
		school.lessons.push({
			class: intern('class', cell('class')),
			teacher: intern('teacher', cell('teacher')),
			subject: cell('subject').trim().replace(/\s+/g, ' '),
			per_week: perWeek as number,
			...(room === '' ? {} : { room: intern('room', room) }),
			max_per_day: maxPerDay as number,
			...(doubles === null ? {} : { doubles }),
			...((pinned as TtSlot[]).length === 0 ? {} : { pinned: pinned as TtSlot[] })
		});
	}
	return errors.length > 0 ? { errors } : { school };
}

interface Found {
	sheet: string;
	line: number;
	/** The cell under a column, trimmed; empty if the sheet has no such column. */
	cell: (column: string) => string;
}

/** The rows of the sheet of a kind, if the workbook has one. */
function beside(sheets: Table['sheets'], kind: keyof typeof BESIDE): Found[] {
	const columns = Object.entries(BESIDE[kind]) as [string, readonly string[]][];
	for (const { name, rows } of sheets) {
		if (rows.length === 0) continue;
		const at = new Map(
			columns.map(([c, names]) => [c, rows[0].fields.findIndex((h) => names.includes(key(h)))])
		);
		if (TOLD_BY[kind].some((c) => at.get(c) === -1)) continue;
		return rows
			.slice(1)
			.map((r) => ({
				sheet: name,
				line: r.line,
				cell: (c: string) => (r.fields[at.get(c)!] ?? '').trim()
			}))
			.filter((r) => columns.some(([c]) => r.cell(c) !== ''));
	}
	return [];
}

/** A whole workbook: the plan, and the sheets beside it (spec 0062). */
function importBook(table: Table, name: string): Imported {
	const errors: string[] = [];
	const say = (row: Found, what: string) =>
		errors.push(`Лист „${row.sheet}“, ред ${row.line}: ${what}.`);
	/** The number in a cell; `other` if it is empty, or if it is wrong, which is said. */
	const number = (row: Found, column: string, what: string, max: number, other: number) => {
		const text = row.cell(column);
		if (text === '') return other;
		const n = count(text, what, max);
		if (typeof n === 'number') return n;
		say(row, n);
		return other;
	};

	const week = beside(table.sheets, 'week').at(0);
	const days = week ? number(week, 'days', 'учебните дни', 7, DEFAULT_DAYS) : DEFAULT_DAYS;
	const periods = week
		? number(week, 'periods', 'часовете на ден', MAX_PERIODS, DEFAULT_PERIODS)
		: DEFAULT_PERIODS;
	// A wrong week would make mistakes of cells that are right.
	if (errors.length > 0) return { errors };
	const read = importRows(table.rows, name, days, periods);
	if ('errors' in read) return read;
	const { school } = read;

	/** Where the row's name is in the plan; -1, and said, if it is not or came before. */
	const named = (row: Found, list: { name: string }[], seen: Set<number>, none: string) => {
		const text = row.cell('name');
		const i = list.findIndex((e) => key(e.name) === key(text));
		if (text === '') say(row, 'липсва име');
		else if (i < 0) say(row, `${none} „${text}“`);
		else if (seen.has(i)) say(row, `„${text}“ е втори път`);
		else {
			seen.add(i);
			return i;
		}
		return -1;
	};
	const classes = new Set<number>();
	for (const row of beside(table.sheets, 'classes')) {
		const i = named(row, school.classes, classes, 'в учебния план няма паралелка');
		if (i < 0) continue;
		const from = number(row, 'from', 'от час', periods, 1);
		const to = number(row, 'to', 'до час', periods, periods);
		const max = number(row, 'max', 'най-много на ден', periods, 0);
		if (from > to) say(row, 'смяната свършва, преди да започне');
		else setShift(school, [i], { from, to, max_per_day: max || null });
	}
	const teachers = new Set<number>();
	for (const row of beside(table.sheets, 'teachers')) {
		const i = named(row, school.teachers, teachers, 'в учебния план няма учител');
		if (i < 0) continue;
		const max = number(row, 'max', 'най-много на ден', periods, 0);
		const most = number(row, 'days', 'най-много дни', days, 0);
		setTeacherMost(school, i, 'max_per_day', max || null);
		setTeacherMost(school, i, 'max_days', most || null);
	}
	const rooms = new Set<number>();
	for (const row of beside(table.sheets, 'rooms')) {
		const i = named(row, school.rooms, rooms, 'в учебния план няма стая');
		if (i >= 0) setCount(school, i, number(row, 'count', 'броят', MAX_ROOMS, 1));
	}
	return errors.length > 0 ? { errors } : read;
}

/** The school's plan as a spreadsheet reads it, and as `importPlan` reads it back. */
export const exportPlan = (school: TtSchool): string =>
	// The mark tells Excel that the file is UTF-8; without it Cyrillic is garbled.
	'\ufeff' + writeCsv(planRows(school).map((r) => r.map(String)));

export const planRows = (school: TtSchool): Sheet['rows'] => [
	PLAN_HEADERS,
	...school.lessons.map((l) => [
		school.classes[l.class].name,
		l.subject,
		school.teachers[l.teacher].name,
		l.per_week,
		l.max_per_day,
		l.room == null ? '' : school.rooms[l.room].name,
		pinsText(l.pinned),
		l.doubles ?? ''
	])
];

export const PLAN_SHEET = 'Учебен план';

const WEEK_HEADERS = ['Учебни дни', 'Часове на ден'];
const CLASS_HEADERS = ['Паралелка', 'От час', 'До час', 'Най-много на ден'];
const TEACHER_HEADERS = ['Учител', 'Най-много на ден', 'Най-много дни'];
const ROOM_HEADERS = ['Стая', 'Брой'];

/** The week, each class's shift and longest day, each teacher's most, and how many of each room there are. */
function besideSheets(school: TtSchool): Sheet[] {
	// Only what the plan names: the rest has no lessons, and would not be found when read.
	const used = new Set(school.lessons.map((l) => l.class));
	const teaches = new Set(school.lessons.map((l) => l.teacher));
	const usedRooms = new Set(school.lessons.map((l) => l.room));
	return [
		{ name: 'Седмица', rows: [WEEK_HEADERS, [school.days, school.periods]] },
		{
			name: 'Паралелки',
			rows: [
				CLASS_HEADERS,
				...school.classes.flatMap((c, i) => {
					const { from, to, max_per_day: max } = shiftOf(school, i);
					return used.has(i) ? [[c.name, from, to, max ?? '']] : [];
				})
			]
		},
		{
			name: 'Учители',
			rows: [
				TEACHER_HEADERS,
				...school.teachers.flatMap((t, i) =>
					teaches.has(i) ? [[t.name, t.max_per_day ?? '', t.max_days ?? '']] : []
				)
			]
		},
		{
			name: 'Стаи',
			rows: [
				ROOM_HEADERS,
				...school.rooms.flatMap((r, i) => (usedRooms.has(i) ? [[r.name, r.count ?? 1]] : []))
			]
		}
	];
}

/** The plan as an Excel workbook, which `importFile` reads back. */
export const planXlsx = (school: TtSchool) =>
	writeXlsx([{ name: PLAN_SHEET, rows: planRows(school) }, ...besideSheets(school)]);

/** An empty plan to fill in: the headers and two rows that show how. */
export const planTemplate = () =>
	writeXlsx([
		{
			name: PLAN_SHEET,
			rows: [
				PLAN_HEADERS,
				['8А', 'Математика', 'Иванова', 4, 2, '', '', 1],
				['8А', 'Физика', 'Петров', 2, 1, 'Лаборатория', 'Пн1', '']
			]
		},
		{ name: 'Седмица', rows: [WEEK_HEADERS, [DEFAULT_DAYS, DEFAULT_PERIODS]] },
		{ name: 'Паралелки', rows: [CLASS_HEADERS, ['8А', 1, DEFAULT_PERIODS, '']] },
		{
			name: 'Учители',
			rows: [TEACHER_HEADERS, ['Иванова', 6, ''], ['Петров', '', 3]]
		},
		{ name: 'Стаи', rows: [ROOM_HEADERS, ['Лаборатория', 1]] }
	]);

/** Text of a file from a spreadsheet: UTF-8, or Windows-1251 as older Excels save CSV. */
export function decodeText(bytes: Uint8Array): string {
	try {
		return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
	} catch {
		return new TextDecoder('windows-1251').decode(bytes);
	}
}

export interface Table {
	/** Of the sheet asked for. */
	rows: CsvRow[];
	/** Every sheet of the workbook; none for a CSV. */
	sheets: { name: string; rows: CsvRow[] }[];
}

/**
 * The rows of a spreadsheet someone picked: of an Excel workbook, the first sheet that
 * `fits` or else the first with anything in it; or why the file cannot be read.
 */
export async function readTable(
	bytes: Uint8Array<ArrayBuffer>,
	fits: (head: CsvRow | undefined) => boolean
): Promise<Table | { errors: string[] }> {
	if (bytes.length > MAX_FILE)
		return {
			errors: ['Файлът е над 5 MB, а трябва да е много по-малък. Проверете дали е правилният.']
		};
	// Told by content, not by name: every ZIP begins with PK, the old .xls with D0 CF.
	if (bytes[0] === 0xd0 && bytes[1] === 0xcf) {
		return {
			errors: [
				'Това е стар файл на Excel (.xls) или файл с парола. Запазете го като .xlsx без парола.'
			]
		};
	}
	try {
		if (bytes[0] !== 0x50 || bytes[1] !== 0x4b) {
			return { rows: parseCsv(decodeText(bytes)), sheets: [] };
		}
		const sheets = await readXlsx(bytes);
		const sheet = sheets.find((s) => fits(s.rows[0])) ?? sheets.find((s) => s.rows.length > 0);
		return { rows: sheet?.rows ?? [], sheets };
	} catch (e) {
		if (!(e instanceof BadZip)) return { errors: [(e as Error).message] };
		return {
			errors: [
				'Файлът не се отваря. Отворете го в Excel, запазете го наново като .xlsx и опитайте пак.'
			]
		};
	}
}

/**
 * A school from a file a deputy director picked: a plan from Excel or as CSV, or a school
 * as JSON (spec 0013), which is taken as it is and checked when saved.
 */
export async function importFile(
	fileName: string,
	bytes: Uint8Array<ArrayBuffer>
): Promise<Imported> {
	const name = fileName.replace(/\.[^.]+$/, '').trim() || 'Училище';
	const text = bytes.length > MAX_FILE ? '' : decodeText(bytes);
	if (text.trimStart().startsWith('{') || (text !== '' && /\.json$/i.test(fileName))) {
		try {
			const school = JSON.parse(text) as TtSchool;
			if (typeof school !== 'object' || school === null || !Array.isArray(school.lessons)) {
				return {
					errors: ['Във файла няма данни за училище. Изберете друг или попълнете празната таблица.']
				};
			}
			return { school };
		} catch {
			return { errors: ['Файлът е повреден. Изтеглете го отново или попълнете празната таблица.'] };
		}
	}
	const table = await readTable(bytes, isPlan);
	return 'errors' in table ? table : importBook(table, name);
}
