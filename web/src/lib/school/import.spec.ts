import { describe, expect, it } from 'vitest';
import vectors from '../../../../templates/tt/vectors.json';
import type { TtSchool } from '#lib/protocol/TtSchool.ts';
import { writeXlsx } from '#lib/files/xlsx.ts';
import { setCount, setShift, setTeacherMost, setWeek } from './edit.ts';
import { exportPlan, importFile, importPlan, planTemplate, planXlsx } from './import.ts';

const schools = (vectors as { school: TtSchool }[]).map((v) => v.school);

const errorsOf = (text: string) => {
	const r = importPlan(text, 'Училище');
	if (!('errors' in r)) throw new Error('imported');
	return r.errors;
};
const schoolOf = (text: string, days?: number, periods?: number) => {
	const r = importPlan(text, 'Училище', days, periods);
	if ('errors' in r) throw new Error(r.errors.join('\n'));
	return r.school;
};

describe('importing a plan', () => {
	it('builds the school from the names, in the order they first appear', () => {
		const s = schoolOf(
			'﻿Паралелка;Предмет;Учител;Часове седмично;Най-много на ден;Стая\r\n' +
				'8А;Математика;Петрова;4;2;\r\n' +
				'8А;Физика и астрономия;Колев;2;;Лаборатория\r\n' +
				'8Б;Математика;  петрова ;4;1;\r\n' +
				'8б;Физическо възпитание;Маринов;3;;Салон\r\n'
		);
		expect(s.days).toBe(5);
		expect(s.periods).toBe(7);
		expect(s.classes.map((c) => c.name)).toEqual(['8А', '8Б']);
		// The same teacher, however the name was typed.
		expect(s.teachers.map((t) => t.name)).toEqual(['Петрова', 'Колев', 'Маринов']);
		expect(s.rooms.map((r) => r.name)).toEqual(['Лаборатория', 'Салон']);
		expect(s.lessons).toEqual([
			{ class: 0, teacher: 0, subject: 'Математика', per_week: 4, max_per_day: 2 },
			{
				class: 0,
				teacher: 1,
				subject: 'Физика и астрономия',
				per_week: 2,
				room: 0,
				max_per_day: 1
			},
			{ class: 1, teacher: 0, subject: 'Математика', per_week: 4, max_per_day: 1 },
			// Three hours over five days: one a day unless the plan says otherwise.
			{
				class: 1,
				teacher: 2,
				subject: 'Физическо възпитание',
				per_week: 3,
				room: 1,
				max_per_day: 1
			}
		]);
	});

	it('knows the columns by other names, in any order, and ignores the rest', () => {
		const s = schoolOf('Учител,Бележка,Клас,Часове,Предмет\nПетрова,x,10А,6,Математика\n');
		expect(s.lessons).toEqual([
			// Six hours over five days: two on some days.
			{ class: 0, teacher: 0, subject: 'Математика', per_week: 6, max_per_day: 2 }
		]);
		// A six-day week spreads them one a day.
		expect(
			schoolOf('Клас,Предмет,Учител,Часове\n10А,Математика,Петрова,6\n', 6).lessons[0].max_per_day
		).toBe(1);
	});

	it('reports every row it cannot read, by line, and imports nothing', () => {
		const errors = errorsOf(
			'Паралелка;Предмет;Учител;Часове седмично;Най-много на ден\n' +
				'8А;Математика;Петрова;4;2\n' +
				'8А;;Петрова;4;2\n' +
				'\n' +
				'8Б;Химия;Колев;две;1\n' +
				'8Б;Химия;Колев;0;1\n' +
				'8Б;Химия;Колев;2;9\n' +
				'8В;История;Маринов;;\n' +
				'8а;математика;ПЕТРОВА;3;1\n' +
				`8В;${'х'.repeat(81)};Маринов;1;1\n`
		);
		expect(errors).toEqual([
			'Ред 3: празно поле „Предмет“.',
			'Ред 5: часовете седмично трябва да е цяло число, а е „две“.',
			'Ред 6: часовете седмично трябва да е от 1 до 35, а е 0.',
			'Ред 7: най-много на ден трябва да е от 1 до 7, а е 9.',
			'Ред 8: празно поле „Часове седмично“.',
			'Ред 9: повтаря ред 2 (същите паралелка, предмет и учител).',
			'Ред 10: име над 80 знака.'
		]);
	});

	it('says which columns are missing, and when there is nothing to import', () => {
		expect(errorsOf('Клас;Учител\n8А;Петрова\n')).toEqual([
			'Ред 1: липсват колони „Предмет“, „Часове седмично“. Първият ред са заглавията.'
		]);
		expect(errorsOf('')).toEqual(['Файлът е празен. Изберете друг.']);
		expect(errorsOf('Клас;Предмет;Учител;Часове\n\n')).toEqual([
			'Под заглавията няма попълнени редове. Попълнете поне един и изберете файла отново.'
		]);
		expect(errorsOf('Клас;Предмет;Учител;Часове\n8А;"Математика;Петрова;4\n')[0]).toContain(
			'Ред 2'
		);
	});

	it('reads pinned hours as a plan writes them (spec 0015)', () => {
		const school = schoolOf(
			'Клас;Предмет;Учител;Часове;Закрепени\n' +
				'8А;Математика;Петрова;4;Пн1 Ср3\n' +
				'8А;Физика;Колев;2;"пн 2, пт7"\n' +
				'8А;Химия;Колев;2;\n'
		);
		expect(school.lessons.map((l) => l.pinned)).toEqual([
			[
				{ day: 0, period: 0 },
				{ day: 2, period: 2 }
			],
			[
				{ day: 0, period: 1 },
				{ day: 4, period: 6 }
			],
			undefined
		]);
		expect('pinned' in school.lessons[2]).toBe(false);
		expect(exportPlan(school).split('\r\n')[1]).toBe('8А;Математика;Петрова;4;1;;Пн1 Ср3;');
	});

	it('says why pinned hours cannot be read', () => {
		expect(
			errorsOf(
				'Клас;Предмет;Учител;Часове;Закрепени\n' +
					'8А;Математика;Петрова;4;Сб1\n' +
					'8Б;Математика;Петрова;4;Пн8\n' +
					'8В;Математика;Петрова;4;Пн0\n' +
					'8Г;Математика;Петрова;4;понеделник\n' +
					'8Д;Математика;Петрова;4;Пн1 пн 1\n' +
					'8Е;Математика;Петрова;2;Пн1 Вт1 Ср1\n'
			)
		).toEqual([
			'Ред 2: закрепеният час „сб1“ е извън седмицата.',
			'Ред 3: закрепеният час „пн8“ е извън седмицата.',
			'Ред 4: закрепеният час „пн0“ е извън седмицата.',
			'Ред 5: „Закрепени“ не се чете: „понеделник“ (пример: Пн1 Ср3).',
			'Ред 6: „пн1“ е закрепен два пъти.',
			'Ред 7: закрепени са 3 часа, а седмично са 2.'
		]);
	});

	it('reads back the plan it exports, for every example school', () => {
		for (const school of schools) {
			const back = schoolOf(exportPlan(school), school.days, school.periods);
			expect(back.lessons).toEqual(school.lessons);
			expect(back.classes.map((c) => c.name)).toEqual(school.classes.map((c) => c.name));
			expect(back.teachers.map((t) => t.name)).toEqual(
				school.teachers
					.filter((_, i) => school.lessons.some((l) => l.teacher === i))
					.map((t) => t.name)
			);
			expect(back.rooms.map((r) => r.name)).toEqual(school.rooms.map((r) => r.name));
		}
	});
});

describe('importing a file', () => {
	const file = (name: string, text: string) => importFile(name, new TextEncoder().encode(text));

	it('takes a JSON school as it is, and a CSV plan named after its file', async () => {
		expect(await file('pmg.json', JSON.stringify(schools[0]))).toEqual({ school: schools[0] });
		const text = 'Клас;Предмет;Учител;Часове\n8А;Математика;Петрова;4\n';
		const plan = await file('ПМГ 2026-27.csv', text);
		expect('school' in plan && plan.school.name).toBe('ПМГ 2026-27');
		expect(await file('x.json', '{ nope')).toEqual({
			errors: ['Файлът е повреден. Изтеглете го отново или попълнете празната таблица.']
		});
		expect(await file('x.json', '[1, 2]')).toEqual({
			errors: ['Във файла няма данни за училище. Изберете друг или попълнете празната таблица.']
		});
		expect(await file('x.json', 'null')).toEqual({
			errors: ['Във файла няма данни за училище. Изберете друг или попълнете празната таблица.']
		});
	});

	it('reads the Excel plan it writes as the plan in CSV', async () => {
		for (const school of schools) {
			const back = await importFile('Училище.xlsx', planXlsx(school));
			// A CSV is the plan alone; the workbook also carries what is asked of each teacher.
			const plan = importPlan(exportPlan(school), 'Училище');
			for (const t of 'school' in plan ? plan.school.teachers : []) {
				const most = school.teachers.find((o) => o.name === t.name)!.max_per_day;
				if (most != null) t.max_per_day = most;
			}
			expect(back).toEqual(plan);
			expect('school' in back && back.school.lessons.length).toBe(school.lessons.length);
		}
		const template = await importFile('Учебен план.xlsx', planTemplate());
		expect('school' in template && template.school.lessons.length).toBe(2);
	});

	it('finds the plan among other sheets and names wrong rows as Excel numbers them', async () => {
		const book = writeXlsx([
			{ name: 'Бележки', rows: [['нещо друго']] },
			{
				name: 'План',
				rows: [
					['Клас', 'Предмет', 'Учител', 'Часове'],
					['8А', 'Математика', 'Петрова', 4],
					['', '', '', ''],
					['8А', 'Физика', '', 2]
				]
			}
		]);
		expect(await importFile('x.xlsx', book)).toEqual({
			errors: ['Ред 4: празно поле „Учител“.']
		});
	});

	it('reads CSV saved by an older Excel in Windows-1251', async () => {
		// „Клас;Предмет;Учител;Часове“ and one row, one byte a letter.
		const cp1251 = (text: string) =>
			Uint8Array.from(text, (c) => {
				const n = c.charCodeAt(0);
				return n >= 0x410 && n <= 0x44f ? n - 0x410 + 0xc0 : n;
			});
		const plan = await importFile(
			'x.csv',
			cp1251('Клас;Предмет;Учител;Часове\r\n8А;Математика;Петрова;4\r\n')
		);
		expect('school' in plan && plan.school.teachers[0].name).toBe('Петрова');
	});

	it('says what to do with a file it cannot open', async () => {
		const errors = async (bytes: Uint8Array<ArrayBuffer>) => {
			const r = await importFile('x.xlsx', bytes);
			return 'errors' in r ? r.errors.join() : '';
		};
		expect(await errors(planXlsx(schools[0]).slice(0, 900))).toContain('запазете го наново');
		expect(await errors(Uint8Array.of(0xd0, 0xcf, 0x11, 0xe0))).toContain('.xls');
		expect(await errors(new Uint8Array(5_000_001))).toContain('5 MB');
	});
});

describe('double lessons in a plan (spec 0062)', () => {
	const read = (doubles: string, perWeek = 4, most = '') =>
		`Клас;Предмет;Учител;Часове;На ден;Блокове по 2 часа\n8А;Химия;Колев;${perWeek};${most};${doubles}\n`;

	it('are read, and two a day follow from them', () => {
		expect(schoolOf(read('1')).lessons[0]).toMatchObject({ doubles: 1, max_per_day: 2 });
		expect(schoolOf(read('0')).lessons[0]).toMatchObject({ doubles: 0, max_per_day: 1 });
		expect(schoolOf(read('')).lessons[0]).not.toHaveProperty('doubles');
	});

	it('are refused where they cannot be, by line', () => {
		for (const text of ['3', 'два', '-1']) {
			expect(errorsOf(read(text))).toEqual([
				'Ред 2: блоковете по 2 часа са от 0 до 2 при 4 седмично.'
			]);
		}
		expect(errorsOf(read('1', 4, '1'))).toEqual([
			'Ред 2: за блок по 2 часа „най-много на ден“ е поне 2.'
		]);
	});
});

describe('the sheets beside the plan (spec 0062)', () => {
	const plan = {
		name: 'План',
		rows: [
			['Клас', 'Предмет', 'Учител', 'Часове', 'Стая'],
			['5А', 'Информатика', 'Петрова', 2, 'Кабинет'],
			['8А', 'Информатика', 'Петрова', 2, 'Кабинет']
		]
	};
	const errorsOfBook = async (...sheets: Parameters<typeof writeXlsx>[0]) => {
		const r = await importFile('x.xlsx', writeXlsx([plan, ...sheets]));
		return 'errors' in r ? r.errors : [];
	};

	it('carry the week, shifts, longest days and room counts out and in', async () => {
		const r = await importFile('Училище.xlsx', writeXlsx([plan]));
		if ('errors' in r) throw new Error(r.errors.join());
		setWeek(r.school, 6, 14);
		setShift(r.school, [0], { from: 8, to: 13, max_per_day: 5 });
		setShift(r.school, [1], { from: 1, to: 7, max_per_day: null });
		setCount(r.school, 0, 3);
		setTeacherMost(r.school, 0, 'max_days', 2);
		setTeacherMost(r.school, 0, 'max_per_day', 6);
		r.school.lessons[0].max_per_day = 2;
		r.school.lessons[0].doubles = 1;
		r.school.lessons[1].doubles = 0;
		expect(await importFile('Училище.xlsx', planXlsx(r.school))).toEqual({ school: r.school });
	});

	it('say which sheet and line is wrong', async () => {
		const classes = (...rows: (string | number)[][]) => ({
			name: 'Смени',
			rows: [['Паралелка', 'От час', 'До час'], ...rows]
		});
		expect(await errorsOfBook(classes(['5А', 1, 4], ['9Я', 1, 4], ['5а', 2, 4]))).toEqual([
			'Лист „Смени“, ред 3: в учебния план няма паралелка „9Я“.',
			'Лист „Смени“, ред 4: „5а“ е втори път.'
		]);
		expect(await errorsOfBook(classes(['5А', 5, 4], ['8А', 1, 9]))).toEqual([
			'Лист „Смени“, ред 2: смяната свършва, преди да започне.',
			'Лист „Смени“, ред 3: до час трябва да е от 1 до 7, а е 9.'
		]);
		const teachers = {
			name: 'Учители',
			rows: [
				['Учител', 'Най-много дни'],
				['Петрова', 6],
				['Колев', 2]
			]
		};
		expect(await errorsOfBook(teachers)).toEqual([
			'Лист „Учители“, ред 2: най-много дни трябва да е от 1 до 5, а е 6.',
			'Лист „Учители“, ред 3: в учебния план няма учител „Колев“.'
		]);
		const week = {
			name: 'Седмица',
			rows: [
				['Учебни дни', 'Часове на ден'],
				[5, 20]
			]
		};
		expect(await errorsOfBook(week)).toEqual([
			'Лист „Седмица“, ред 2: часовете на ден трябва да е от 1 до 14, а е 20.'
		]);
		const rooms = {
			name: 'Стаи',
			rows: [
				['Стая', 'Брой'],
				['Кабинет', 'три']
			]
		};
		expect(await errorsOfBook(rooms)).toEqual([
			'Лист „Стаи“, ред 2: броят трябва да е цяло число, а е „три“.'
		]);
	});
});
