import { describe, expect, it } from 'vitest';
import { EXAMPLE_TASKS, EXAMPLE_TEXT, MAX_TASKS, parseTasks } from './pytest.ts';

const task = (id: string) => ({
	id,
	solution: 'x = 1\n',
	tests: 'def test_x():\n    assert x == 1\n'
});

describe('parseTasks', () => {
	it('reads JSON Lines, an array and the params', () => {
		const lines = [task('a'), task('b')].map((t) => JSON.stringify(t)).join('\n');
		expect(parseTasks(lines)).toEqual([task('a'), task('b')]);
		expect(parseTasks(JSON.stringify([task('a')]))).toEqual([task('a')]);
		expect(parseTasks(JSON.stringify({ tasks: [task('a')] }))).toEqual([task('a')]);
		expect(parseTasks('  \n ')).toEqual([]);
	});

	it('reads its own example', () => {
		expect(parseTasks(EXAMPLE_TEXT)).toEqual(EXAMPLE_TASKS);
	});

	it('drops fields it does not know', () => {
		expect(parseTasks(JSON.stringify({ ...task('a'), extra: 1 }))).toEqual([task('a')]);
	});

	it('refuses what the coordinator would', () => {
		expect(() => parseTasks('{"id": "a"')).toThrow(/Ред 1 не се чете/);
		expect(() => parseTasks(JSON.stringify({ id: 'a', solution: '' }))).toThrow(/tests/);
		expect(() => parseTasks(JSON.stringify({ ...task('a'), tests: 'assert 1' }))).toThrow(
			/тестове/
		);
		expect(() =>
			parseTasks([task('a'), task('a')].map((t) => JSON.stringify(t)).join('\n'))
		).toThrow(/два пъти/);
		expect(() =>
			parseTasks(JSON.stringify({ ...task('a'), solution: 'x'.repeat(70_000) }))
		).toThrow(/64 KB/);
		const many = Array.from({ length: MAX_TASKS + 1 }, (_, i) => task(`t${i}`));
		expect(() => parseTasks(JSON.stringify(many))).toThrow(/500/);
	});
});
