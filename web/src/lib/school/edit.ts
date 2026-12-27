// Changes a deputy director makes to a school in the editor (spec 0014). Each changes
// the school in place (the editor's state) or throws a message to show, leaving it as it
// was. Lessons refer to classes, teachers and rooms by their place in the lists, so
// removing one renumbers the lessons after it.

import type { TtSchool } from '#lib/protocol/TtSchool.ts';
import type { TtSlot } from '#lib/protocol/TtSlot.ts';

export type Kind = 'class' | 'teacher' | 'room';

export const MAX_NAME = 80;
/** Two shifts of seven (spec 0062). */
export const MAX_PERIODS = 14;
export const MAX_ROOMS = 50;

const LIST = { class: 'classes', teacher: 'teachers', room: 'rooms' } as const;
const WHAT = { class: 'паралелка', teacher: 'учител', room: 'стая' } as const;

const key = (s: string) => s.trim().replace(/\s+/g, ' ').toLocaleLowerCase('bg');

function names(school: TtSchool, kind: Kind): string[] {
	return school[LIST[kind]].map((e) => e.name);
}

/** A tidy name for `kind`, or a message why it cannot be one. */
function checked(school: TtSchool, kind: Kind, name: string, except?: number): string {
	const tidy = name.trim().replace(/\s+/g, ' ');
	if (tidy === '') throw new Error('Името е празно.');
	if (tidy.length > MAX_NAME) throw new Error(`Името е над ${MAX_NAME} знака.`);
	const same = names(school, kind).findIndex((n, i) => i !== except && key(n) === key(tidy));
	if (same >= 0) throw new Error(`Вече има ${WHAT[kind]} „${names(school, kind)[same]}“.`);
	return tidy;
}

/** Adds a class, teacher or room; its index. */
export function add(school: TtSchool, kind: Kind, name: string): number {
	const n = checked(school, kind, name);
	if (kind === 'room') return school.rooms.push({ name: n }) - 1;
	if (kind === 'class') return school.classes.push({ name: n, unavailable: [] }) - 1;
	return school.teachers.push({ name: n, unavailable: [] }) - 1;
}

/** The index of the entry called `name`, adding it if there is none. */
export function findOrAdd(school: TtSchool, kind: Kind, name: string): number {
	const i = names(school, kind).findIndex((n) => key(n) === key(name));
	return i >= 0 ? i : add(school, kind, name);
}

/** Renames an entry; lessons follow, as they refer to it by place. */
export function rename(school: TtSchool, kind: Kind, index: number, name: string) {
	school[LIST[kind]][index].name = checked(school, kind, name, index);
}

const uses = (school: TtSchool, kind: Kind, index: number) =>
	school.lessons.filter((l) => (kind === 'room' ? l.room === index : l[kind] === index));

/** Removes an entry no lesson needs; otherwise says which lessons do. */
export function remove(school: TtSchool, kind: Kind, index: number) {
	const used = uses(school, kind, index);
	if (used.length > 0) {
		const shown = used
			.slice(0, 3)
			.map((l) => `${school.classes[l.class].name} ${l.subject}`)
			.join(', ');
		const more = used.length > 3 ? ` и още ${used.length - 3}` : '';
		throw new Error(
			`„${school[LIST[kind]][index].name}“ още има часове: ${shown}${more}. Първо ги махнете или сменете.`
		);
	}
	school[LIST[kind]].splice(index, 1);
	for (const l of school.lessons) {
		if (kind === 'room') {
			if (l.room != null && l.room > index) l.room--;
		} else if (l[kind] > index) {
			l[kind]--;
		}
	}
}

const sameSlot = (a: TtSlot, b: TtSlot) => a.day === b.day && a.period === b.period;

/** Marks a slot unavailable for a class or teacher, or available again. */
export function toggleUnavailable(
	school: TtSchool,
	kind: 'class' | 'teacher',
	index: number,
	slot: TtSlot
) {
	const entry = school[LIST[kind]][index];
	const at = entry.unavailable.findIndex((s) => sameSlot(s, slot));
	if (at >= 0) entry.unavailable.splice(at, 1);
	else entry.unavailable.push({ day: slot.day, period: slot.period });
	entry.unavailable.sort((a, b) => a.day - b.day || a.period - b.period);
}

/** Changes the week; slots outside it are forgotten, limits kept within it. */
export function setWeek(school: TtSchool, days: number, periods: number) {
	if (!Number.isInteger(days) || days < 1 || days > 7) throw new Error('Дните са от 1 до 7.');
	if (!Number.isInteger(periods) || periods < 1 || periods > MAX_PERIODS) {
		throw new Error(`Часовете на ден са от 1 до ${MAX_PERIODS}.`);
	}
	school.days = days;
	school.periods = periods;
	const inWeek = (s: TtSlot) => s.day < days && s.period < periods;
	for (const e of [...school.teachers, ...school.classes])
		e.unavailable = e.unavailable.filter(inWeek);
	for (const t of school.teachers) {
		if (t.max_per_day != null && t.max_per_day > periods) t.max_per_day = periods;
		if (t.max_days != null && t.max_days >= days) delete t.max_days;
	}
	for (const c of school.classes) {
		// A shift that is gone from the day whole is forgotten; one cut short ends with it.
		if ((c.from ?? 0) >= periods) delete c.from;
		if (c.to != null && c.to >= periods - 1) delete c.to;
		if (c.max_per_day != null && c.max_per_day > periods) c.max_per_day = periods;
	}
	for (const l of school.lessons) {
		l.max_per_day = Math.min(l.max_per_day, periods);
		if (l.doubles != null) l.doubles = l.max_per_day < 2 ? 0 : Math.min(l.doubles, days);
		setPins(l, (l.pinned ?? []).filter(inWeek));
	}
}

/** When some classes may have lessons (spec 0062), periods counted from 1 as people do. */
export interface ShiftInput {
	from: number;
	to: number;
	/** Most periods in a day; null for as many as the shift has. */
	max_per_day: number | null;
}

/** Gives every class in `classes` the same shift and longest day. */
export function setShift(school: TtSchool, classes: Iterable<number>, input: ShiftInput) {
	const { from, to, max_per_day: max } = input;
	const inDay = (n: number) => Number.isInteger(n) && n >= 1 && n <= school.periods;
	if (!inDay(from) || !inDay(to)) {
		throw new Error(`Часовете на смяната са от 1 до ${school.periods}.`);
	}
	if (from > to) throw new Error('Смяната свършва, преди да започне.');
	if (max !== null && (!Number.isInteger(max) || max < 1 || max > school.periods)) {
		throw new Error(`Най-много на ден е от 1 до ${school.periods} или празно.`);
	}
	for (const i of classes) {
		const c = school.classes[i];
		// The whole day and no limit are said by leaving them out, as in a school without shifts.
		delete c.from;
		delete c.to;
		delete c.max_per_day;
		if (from > 1) c.from = from - 1;
		if (to < school.periods) c.to = to - 1;
		if (max !== null) c.max_per_day = max;
	}
}

/** A class's shift and longest day as `setShift` takes them. */
export function shiftOf(school: TtSchool, index: number): ShiftInput {
	const c = school.classes[index];
	return {
		from: (c.from ?? 0) + 1,
		to: (c.to ?? school.periods - 1) + 1,
		max_per_day: c.max_per_day ?? null
	};
}

/** How many rooms of a kind there are. */
export function setCount(school: TtSchool, index: number, count: number) {
	if (!Number.isInteger(count) || count < 1 || count > MAX_ROOMS) {
		throw new Error(`Броят на стаите е от 1 до ${MAX_ROOMS}.`);
	}
	if (count === 1) delete school.rooms[index].count;
	else school.rooms[index].count = count;
}

/** A teacher's most periods a day or most days a week; null for as many as it takes. */
export function setTeacherMost(
	school: TtSchool,
	index: number,
	field: 'max_per_day' | 'max_days',
	most: number | null
) {
	const teacher = school.teachers[index];
	const limit = field === 'max_days' ? school.days : school.periods;
	if (most !== null && (!Number.isInteger(most) || most < 1 || most > limit)) {
		throw new Error(
			field === 'max_days'
				? `Най-много дни са от 1 до ${limit} или празно.`
				: `Най-много на ден е от 1 до ${limit} или празно.`
		);
	}
	// Every day of the week is no wish at all.
	if (most === null || (field === 'max_days' && most === limit)) delete teacher[field];
	else teacher[field] = most;
}

/** Why a lesson cannot have so many blocks of two hours a week, or null if it can. */
export function doublesProblem(
	doubles: number,
	perWeek: number,
	maxPerDay: number,
	days: number
): string | null {
	const most = Math.min(Math.floor(perWeek / 2), days);
	if (!Number.isInteger(doubles) || doubles < 0 || doubles > most) {
		return `блоковете по 2 часа са от 0 до ${most} при ${perWeek} седмично`;
	}
	if (doubles > 0 && maxPerDay < 2) return 'за блок по 2 часа „най-много на ден“ е поне 2';
	return null;
}

type Lesson = TtSchool['lessons'][number];

/** A lesson's pins in slot order, or none: a school without pins has no `pinned`. */
function setPins(lesson: Lesson, pins: TtSlot[]) {
	if (pins.length === 0) {
		delete lesson.pinned;
		return;
	}
	lesson.pinned = pins
		.map((s) => ({ day: s.day, period: s.period }))
		.sort((a, b) => a.day - b.day || a.period - b.period);
}

/** Pins an hour of a lesson at a slot, or unpins it (spec 0015). */
export function togglePin(school: TtSchool, index: number, slot: TtSlot) {
	const l = school.lessons[index];
	const pins = l.pinned ?? [];
	if (pins.some((s) => sameSlot(s, slot))) {
		setPins(
			l,
			pins.filter((s) => !sameSlot(s, slot))
		);
		return;
	}
	if (slot.day >= school.days || slot.period >= school.periods) {
		throw new Error('Часът е извън седмицата.');
	}
	if (pins.length >= l.per_week) {
		throw new Error(
			`${l.subject} има ${l.per_week} ${l.per_week === 1 ? 'час' : 'часа'} седмично и всички са закрепени. Първо откачете един.`
		);
	}
	setPins(l, [...pins, slot]);
}

export interface LessonInput {
	class: string;
	subject: string;
	teacher: string;
	per_week: number;
	max_per_day: number;
	/** Blocks of two hours in a row a week; null if it does not matter. */
	doubles: number | null;
	/** Empty for none. */
	room: string;
}

function lessonOf(school: TtSchool, input: LessonInput) {
	const subject = input.subject.trim().replace(/\s+/g, ' ');
	if (subject === '') throw new Error('Предметът е празен.');
	if (subject.length > MAX_NAME) throw new Error(`Предметът е над ${MAX_NAME} знака.`);
	const week = school.days * school.periods;
	if (!Number.isInteger(input.per_week) || input.per_week < 1 || input.per_week > week) {
		throw new Error(`Часовете седмично са от 1 до ${week}.`);
	}
	if (
		!Number.isInteger(input.max_per_day) ||
		input.max_per_day < 1 ||
		input.max_per_day > school.periods
	) {
		throw new Error(`Най-много на ден е от 1 до ${school.periods}.`);
	}
	if (input.doubles !== null) {
		const why = doublesProblem(input.doubles, input.per_week, input.max_per_day, school.days);
		if (why) throw new Error(`${why[0].toLocaleUpperCase('bg')}${why.slice(1)}.`);
	}
	// Names are checked before anything is added, so a refused lesson adds nothing.
	for (const kind of ['class', 'teacher', 'room'] as const) {
		const name = input[kind].trim();
		if (kind === 'room' && name === '') continue;
		const exists = names(school, kind).some((n) => key(n) === key(name));
		if (!exists) checked(school, kind, name);
	}
	const room = input.room.trim();
	return {
		class: findOrAdd(school, 'class', input.class),
		teacher: findOrAdd(school, 'teacher', input.teacher),
		subject,
		per_week: input.per_week,
		...(room === '' ? {} : { room: findOrAdd(school, 'room', room) }),
		max_per_day: input.max_per_day,
		...(input.doubles === null ? {} : { doubles: input.doubles })
	};
}

/** Adds a lesson, adding the class, teacher or room it names if they are new; its index. */
export function addLesson(school: TtSchool, input: LessonInput): number {
	return school.lessons.push(lessonOf(school, input)) - 1;
}

/** Changes a lesson the same way; it keeps its pins, as many as its new hours allow. */
export function updateLesson(school: TtSchool, index: number, input: LessonInput) {
	const pins = school.lessons[index].pinned ?? [];
	const lesson: Lesson = lessonOf(school, input);
	setPins(lesson, pins.slice(0, lesson.per_week));
	school.lessons[index] = lesson;
}

export function removeLesson(school: TtSchool, index: number) {
	school.lessons.splice(index, 1);
}

/** A lesson as the editor's form shows it. */
export function inputOf(school: TtSchool, index: number): LessonInput {
	const l = school.lessons[index];
	return {
		class: school.classes[l.class].name,
		subject: l.subject,
		teacher: school.teachers[l.teacher].name,
		per_week: l.per_week,
		max_per_day: l.max_per_day,
		doubles: l.doubles ?? null,
		room: l.room == null ? '' : school.rooms[l.room].name
	};
}

/** A new, empty school of a week of `days` by `periods`. */
export function emptySchool(name: string, days = 5, periods = 7): TtSchool {
	return { name, days, periods, teachers: [], classes: [], rooms: [], lessons: [] };
}
