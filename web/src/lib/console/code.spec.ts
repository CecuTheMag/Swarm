import { describe, expect, it } from 'vitest';
import { EXAMPLE_TASKS, EXAMPLE_TEXT, parseCodeTasks } from './code.ts';

const task = (id: string) => ({
	id,
	statement: 'Write f().',
	visible: 'def test_a():\n    assert f() == 1\n',
	hidden: 'def test_b():\n    assert f() == 1\n'
});

describe('parseCodeTasks', () => {
	it('reads JSON Lines and an array, and its own example', () => {
		expect(parseCodeTasks([task('a'), task('b')].map((t) => JSON.stringify(t)).join('\n'))).toEqual(
			[task('a'), task('b')]
		);
		expect(parseCodeTasks(JSON.stringify([task('a')]))).toEqual([task('a')]);
		expect(parseCodeTasks(EXAMPLE_TEXT)).toEqual(EXAMPLE_TASKS);
	});

	it('refuses what the coordinator would', () => {
		expect(() => parseCodeTasks(JSON.stringify({ ...task('a'), hidden: undefined }))).toThrow(
			/hidden/
		);
		expect(() => parseCodeTasks(JSON.stringify({ ...task('a'), hidden: 'assert f()' }))).toThrow(
			/скрити/
		);
		expect(() =>
			parseCodeTasks(JSON.stringify({ ...task('a'), hidden: 'def test_a():\n    pass\n' }))
		).toThrow(/и видим, и скрит/);
		expect(() =>
			parseCodeTasks([task('a'), task('a')].map((t) => JSON.stringify(t)).join('\n'))
		).toThrow(/два пъти/);
		expect(() => parseCodeTasks(JSON.stringify({ ...task('a'), statement: ' ' }))).toThrow(
			/условие/
		);
	});
});
