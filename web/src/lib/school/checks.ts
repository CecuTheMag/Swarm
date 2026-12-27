// What makes a school's timetable impossible, or a rule of it unreachable, said before
// a search starts (spec 0014). These are counts only: a school that passes can still have
// no valid timetable, and the search then reports its conflicts.

import { atSlot, forSlot, inShift } from '#lib/console/timetable.ts';
import type { TtSchool } from '#lib/protocol/TtSchool.ts';

export interface Finding {
	/** `problem`: no valid timetable exists. `warning`: a preference cannot be met. */
	level: 'problem' | 'warning';
	/** Where to look: a class, teacher or room by its place in its list. */
	about: { kind: 'class' | 'teacher' | 'room' | 'lesson'; index: number };
	text: string;
}

const hours = (n: number) => (n === 1 ? '1 час' : `${n} часа`);

export function check(school: TtSchool): Finding[] {
	const week = school.days * school.periods;
	const inWeek = (s: { day: number; period: number }) =>
		s.day < school.days && s.period < school.periods;
	const free = (unavailable: { day: number; period: number }[]) =>
		week - new Set(unavailable.filter(inWeek).map((s) => s.day * school.periods + s.period)).size;
	const sum = (pick: (l: TtSchool['lessons'][number]) => boolean) =>
		school.lessons.filter(pick).reduce((n, l) => n + l.per_week, 0);
	/** The most hours a teacher can have in their `most` freest days. */
	const inDays = (t: TtSchool['teachers'][number], most: number) => {
		const away = new Set(t.unavailable.map((s) => s.day * school.periods + s.period));
		const open = Array.from({ length: school.days }, (_, day) => {
			let n = 0;
			for (let p = 0; p < school.periods; p++) if (!away.has(day * school.periods + p)) n++;
			return Math.min(n, t.max_per_day ?? n);
		});
		return open
			.sort((a, b) => b - a)
			.slice(0, most)
			.reduce((n, o) => n + o, 0);
	};
	const found: Finding[] = [];

	school.classes.forEach((c, index) => {
		const need = sum((l) => l.class === index);
		const away = new Set(c.unavailable.map((s) => s.day * school.periods + s.period));
		let can = 0;
		for (let day = 0; day < school.days; day++) {
			let open = 0;
			for (let p = 0; p < school.periods; p++) {
				if (inShift(school, c, p) && !away.has(day * school.periods + p)) open++;
			}
			can += Math.min(open, c.max_per_day ?? open);
		}
		if ((c.from ?? 0) > (c.to ?? school.periods - 1) || (c.to ?? 0) >= school.periods) {
			found.push({
				level: 'problem',
				about: { kind: 'class', index },
				text: `Смяната на ${c.name} не се побира в деня: той има ${hours(school.periods)}.`
			});
		} else if (need > can) {
			found.push({
				level: 'problem',
				about: { kind: 'class', index },
				text: `${c.name} има ${hours(need)} седмично, а седмицата ѝ има ${hours(can)}.`
			});
		}
	});

	school.teachers.forEach((t, index) => {
		const need = sum((l) => l.teacher === index);
		const can = free(t.unavailable);
		if (need > can) {
			found.push({
				level: 'problem',
				about: { kind: 'teacher', index },
				text: `${t.name} преподава ${hours(need)} седмично, а е на разположение ${hours(can)}.`
			});
		} else if (t.max_days != null && need > inDays(t, t.max_days)) {
			found.push({
				level: 'warning',
				about: { kind: 'teacher', index },
				text: `${t.name} преподава ${hours(need)} седмично: не се събират в ${t.max_days === 1 ? '1 ден' : `${t.max_days} дни`}.`
			});
		} else if (t.max_per_day != null && need > t.max_per_day * school.days) {
			found.push({
				level: 'warning',
				about: { kind: 'teacher', index },
				text: `${t.name} преподава ${hours(need)} седмично: повече от ${t.max_per_day} на ден в някои дни.`
			});
		}
	});

	school.rooms.forEach((r, index) => {
		const need = sum((l) => l.room === index);
		const can = week * (r.count ?? 1);
		if (need > can) {
			found.push({
				level: 'problem',
				about: { kind: 'room', index },
				text: `Стаята „${r.name}“ трябва да е свободна ${hours(need)} седмично, а седмицата има ${hours(can)}.`
			});
		}
	});

	// Pinned hours (spec 0015) the school itself makes impossible: at a slot their
	// teacher or class is away, or two of one teacher, class or room at one slot.
	const lessonName = (l: TtSchool['lessons'][number]) =>
		`${school.classes[l.class]?.name ?? '?'}, ${l.subject}`;
	const pinnedAt = new Map<string, number[]>();
	school.lessons.forEach((l, index) => {
		for (const s of l.pinned ?? []) {
			const at = forSlot(s.day, s.period);
			const away = (list: { day: number; period: number }[] | undefined) =>
				(list ?? []).some((u) => u.day === s.day && u.period === s.period);
			const teacher = school.teachers[l.teacher];
			if (teacher && away(teacher.unavailable)) {
				found.push({
					level: 'problem',
					about: { kind: 'lesson', index },
					text: `${lessonName(l)}: закрепен ${at}, когато ${teacher.name} отсъства.`
				});
			}
			const its = school.classes[l.class];
			if (away(its?.unavailable) || (its && !inShift(school, its, s.period))) {
				found.push({
					level: 'problem',
					about: { kind: 'lesson', index },
					text: `${lessonName(l)}: закрепен ${at}, когато паралелката няма часове.`
				});
			}
			const keys = [`teacher ${l.teacher}`, `class ${l.class}`];
			if (l.room != null) keys.push(`room ${l.room}`);
			for (const k of keys) {
				const slot = `${k} ${s.day} ${s.period}`;
				pinnedAt.set(slot, [...(pinnedAt.get(slot) ?? []), index]);
			}
		}
	});
	for (const [slot, lessons] of pinnedAt) {
		const [kind, which, day, period] = slot.split(' ');
		const i = Number(which);
		if (lessons.length <= (kind === 'room' ? (school.rooms[i]?.count ?? 1) : 1)) continue;
		const at = atSlot(Number(day), Number(period));
		const list = lessons.map((l) => lessonName(school.lessons[l])).join(' и ');
		const who =
			kind === 'teacher'
				? school.teachers[i]?.name
				: kind === 'class'
					? school.classes[i]?.name
					: school.rooms[i]?.name;
		found.push({
			level: 'problem',
			about: { kind: 'lesson', index: lessons[1] },
			text: `${who} има ${lessons.length} закрепени часа ${at}: ${list}.`
		});
	}

	school.lessons.forEach((l, index) => {
		if (l.per_week > l.max_per_day * school.days) {
			found.push({
				level: 'warning',
				about: { kind: 'lesson', index },
				text:
					`${school.classes[l.class]?.name ?? '?'}, ${l.subject}: ${hours(l.per_week)} седмично ` +
					`при най-много ${l.max_per_day} на ден: някои дни ще имат повече.`
			});
		}
	});
	return found;
}
