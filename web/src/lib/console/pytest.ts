// Python test jobs in the console (spec 0025): tasks from a file or the form, each a
// solution and its tests, checked in the sandbox of two native agents.

import type { PytestTask } from '#lib/protocol/PytestTask.ts';

export const MAX_TASKS = 500;
const MAX_SOURCE = 64 * 1024;

/** Three small tasks, one of them wrong, to show what a result looks like. */
export const EXAMPLE_TASKS: PytestTask[] = [
	{
		id: 'fizzbuzz',
		solution:
			'def fizzbuzz(n):\n    if n % 15 == 0:\n        return "FizzBuzz"\n    if n % 3 == 0:\n        return "Fizz"\n    if n % 5 == 0:\n        return "Buzz"\n    return str(n)\n',
		tests:
			'def test_numbers():\n    assert fizzbuzz(1) == "1"\n    assert fizzbuzz(7) == "7"\n\ndef test_fizz():\n    assert fizzbuzz(9) == "Fizz"\n\ndef test_buzz():\n    assert fizzbuzz(10) == "Buzz"\n\ndef test_both():\n    assert fizzbuzz(30) == "FizzBuzz"\n'
	},
	{
		id: 'palindrome',
		solution:
			'def is_palindrome(s):\n    t = [c.lower() for c in s if c.isalnum()]\n    return t == t[::-1]\n',
		tests:
			'def test_simple():\n    assert is_palindrome("level")\n\ndef test_sentence():\n    assert is_palindrome("A man, a plan, a canal: Panama")\n\ndef test_not():\n    assert not is_palindrome("swarm")\n'
	},
	{
		id: 'median',
		solution: 'def median(xs):\n    xs = sorted(xs)\n    return xs[len(xs) // 2]\n',
		tests:
			'def test_odd():\n    assert median([3, 1, 2]) == 2\n\ndef test_even():\n    assert median([4, 1, 3, 2]) == 2.5\n'
	}
];

/** The example as the form shows it: one task per line. */
export const EXAMPLE_TEXT = EXAMPLE_TASKS.map((t) => JSON.stringify(t)).join('\n');

/**
 * Tasks from text: JSON Lines (one task per line), a JSON array of tasks, or the job's
 * params (`{"tasks": [...]}`). Each task has `id`, `solution` and `tests`, all text.
 */
export function parseTasks(text: string): PytestTask[] {
	const trimmed = text.trim();
	if (trimmed === '') return [];
	let items: unknown[];
	if (trimmed.startsWith('[') || /^\{\s*"tasks"\s*:/.test(trimmed)) {
		let value: unknown;
		try {
			value = JSON.parse(trimmed);
		} catch {
			throw new Error(
				'Файлът не се чете: някъде липсва скоба, кавичка или запетая. Поправете го или започнете от примера.'
			);
		}
		const list = Array.isArray(value) ? value : (value as { tasks?: unknown }).tasks;
		if (!Array.isArray(list)) throw new Error('Във файла няма списък "tasks". Вижте примера.');
		items = list;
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
		const t = item as Partial<Record<keyof PytestTask, unknown>> | null;
		const where = `Задача ${i + 1}`;
		if (!t || typeof t !== 'object')
			throw new Error(`${where} трябва да е във фигурни скоби, както в примера.`);
		for (const field of ['id', 'solution', 'tests'] as const) {
			if (typeof t[field] !== 'string')
				throw new Error(`${where} няма поле "${field}" с текст. Вижте примера.`);
		}
		const task = { id: t.id as string, solution: t.solution as string, tests: t.tests as string };
		if (task.id === '' || task.id.length > 200)
			throw new Error(`${where}: id е от 1 до 200 знака.`);
		if (seen.has(task.id)) throw new Error(`Името „${task.id}“ се среща два пъти.`);
		seen.add(task.id);
		if (!task.tests.includes('def test_')) {
			throw new Error(`„${task.id}“ няма тестове (функции test_…).`);
		}
		const bytes = (s: string) => new TextEncoder().encode(s).length;
		if (bytes(task.solution) > MAX_SOURCE || bytes(task.tests) > MAX_SOURCE) {
			throw new Error(`„${task.id}“: решението или тестовете са над 64 KB.`);
		}
		return task;
	});
}

/** A test outcome in words. */
export const OUTCOME_TEXT: Record<string, string> = {
	pass: 'минава',
	fail: 'не минава',
	error: 'грешка',
	not_run: 'не е стигнат'
};

/** How a run ended, in words; nothing for a normal end. */
export const ENDED_TEXT: Record<string, string> = {
	exited: '',
	out_of_time: 'спрян: твърде дълго',
	out_of_memory: 'спрян: твърде много памет',
	trapped: 'спрян: грешка в средата'
};
