// Code written by a language model in the console (spec 0025): tasks with a statement,
// visible tests (the writer runs them) and hidden tests (only the checkers see them).

import type { CodeTask } from '#lib/protocol/CodeTask.ts';

export const MAX_TASKS = 500;

/** Three small tasks to show what a result looks like. */
export const EXAMPLE_TASKS: CodeTask[] = [
	{
		id: 'remove-occ',
		statement:
			'Write a function remove_Occ(s, ch) that removes the first and last occurrence of the character ch from the string s.',
		visible: 'def test_1():\n    assert remove_Occ("hello", "l") == "heo"\n',
		hidden:
			'def test_2():\n    assert remove_Occ("abcda", "a") == "bcd"\n\ndef test_3():\n    assert remove_Occ("PHP", "P") == "H"\n'
	},
	{
		id: 'sort-matrix',
		statement:
			'Write a function sort_matrix(M) that sorts the rows of the matrix M (a list of lists) in ascending order of the sum of each row.',
		visible:
			'def test_1():\n    assert sort_matrix([[1, 2, 3], [2, 4, 5], [1, 1, 1]]) == [[1, 1, 1], [1, 2, 3], [2, 4, 5]]\n',
		hidden:
			'def test_2():\n    assert sort_matrix([[5, 8, 9], [6, 4, 3], [2, 1, 4]]) == [[2, 1, 4], [6, 4, 3], [5, 8, 9]]\n'
	},
	{
		id: 'first-repeated',
		statement:
			'Write a function first_repeated_char(s) that returns the first character of s whose second occurrence comes first, or None if no character repeats.',
		visible: 'def test_1():\n    assert first_repeated_char("abcabc") == "a"\n',
		hidden:
			'def test_2():\n    assert first_repeated_char("abc") is None\n\ndef test_3():\n    assert first_repeated_char("abba") == "b"\n'
	}
];

export const EXAMPLE_TEXT = EXAMPLE_TASKS.map((t) => JSON.stringify(t)).join('\n');

const testNames = (source: string) =>
	source
		.split(/\r?\n/)
		.filter((l) => l.startsWith('def test_'))
		.map((l) => l.slice(4).split('(')[0]);

/**
 * Tasks from JSON Lines (one per line) or a JSON array: `id`, `statement`, `visible` and
 * `hidden`, all text; visible and hidden tests are `test_…` functions with different
 * names.
 */
export function parseCodeTasks(text: string): CodeTask[] {
	const trimmed = text.trim();
	if (trimmed === '') return [];
	let items: unknown[];
	if (trimmed.startsWith('[')) {
		try {
			items = JSON.parse(trimmed);
		} catch {
			throw new Error(
				'Файлът не се чете: някъде липсва скоба, кавичка или запетая. Поправете го или започнете от примера.'
			);
		}
	} else {
		items = trimmed
			.split(/\r?\n/)
			.map((l) => l.trim())
			.filter((l) => l !== '')
			.map((line, i) => {
				try {
					return JSON.parse(line);
				} catch {
					throw new Error(
						`Ред ${i + 1} не се чете: липсва скоба, кавичка или запетая. Поправете го или вижте примера.`
					);
				}
			});
	}
	if (items.length > MAX_TASKS) throw new Error(`Най-много ${MAX_TASKS} задачи.`);
	const seen = new Set<string>();
	return items.map((item, i) => {
		const t = item as Partial<Record<keyof CodeTask, unknown>> | null;
		const where = `Задача ${i + 1}`;
		if (!t || typeof t !== 'object')
			throw new Error(`${where} трябва да е във фигурни скоби, както в примера.`);
		for (const field of ['id', 'statement', 'visible', 'hidden'] as const) {
			if (typeof t[field] !== 'string')
				throw new Error(`${where} няма поле "${field}" с текст. Вижте примера.`);
		}
		const task: CodeTask = {
			id: t.id as string,
			statement: t.statement as string,
			visible: t.visible as string,
			hidden: t.hidden as string
		};
		if (task.id === '' || task.id.length > 200)
			throw new Error(`${where}: id е от 1 до 200 знака.`);
		if (seen.has(task.id)) throw new Error(`Името „${task.id}“ се среща два пъти.`);
		seen.add(task.id);
		if (task.statement.trim() === '') throw new Error(`„${task.id}“ няма условие.`);
		const visible = testNames(task.visible);
		const hidden = testNames(task.hidden);
		if (visible.length === 0 || hidden.length === 0) {
			throw new Error(`„${task.id}“ има нужда от видими и скрити тестове (функции test_…).`);
		}
		const twice = hidden.find((n) => visible.includes(n));
		if (twice) throw new Error(`„${task.id}“: ${twice} е и видим, и скрит.`);
		return task;
	});
}
