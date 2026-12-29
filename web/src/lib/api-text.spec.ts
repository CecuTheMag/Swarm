import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { ApiFailure, failureText } from './api.ts';
import { sayRefusal } from './api-text.ts';

const SOURCE = new URL('../../../crates/coordinator/src/', import.meta.url);

/** Only programs that call the API can cause these; no page of the site does. */
const PROGRAMS_ONLY = [
	'one chat request goes through /v1/chat/completions',
	'test models run only where SWARM_TEST_MODELS=1',
	'template or job is required',
	'is not a day (YYYY-MM-DD)',
	'unknown time zone',
	'from must be at most 366 days before to'
];

/** Every message of an `AppError` in the coordinator's source, its placeholders filled. */
function refusals(): string[] {
	const found = new Set<string>();
	for (const file of readdirSync(SOURCE).filter((f) => f.endsWith('.rs'))) {
		const text = readFileSync(new URL(file, SOURCE), 'utf8').split('#[cfg(test)]')[0];
		const calls =
			/(?:BadRequest|Conflict|Unavailable)\(\s*(?:format!\(\s*)?"((?:[^"\\]|\\[\s\S])*)"/g;
		for (const [, message] of text.matchAll(calls)) {
			found.add(message.replace(/\\\n\s*/g, '').replace(/\{[^}]*\}/g, '7'));
		}
	}
	return [...found];
}

describe('what the server refuses', () => {
	it('is said in Bulgarian, every message the source has', () => {
		const all = refusals();
		expect(all.length).toBeGreaterThan(50);
		const unsaid = all.filter(
			(m) => !PROGRAMS_ONLY.some((p) => m.includes(p)) && !/[а-я]/i.test(sayRefusal(m) ?? '')
		);
		expect(unsaid).toEqual([]);
	});

	it('names what the person needs to know', () => {
		expect(sayRefusal('a password of at least 10 characters')).toContain('поне 10 знака');
		expect(sayRefusal('the only owner of: Кабинет 5, Училище')).toContain('Кабинет 5, Училище');
		expect(
			sayRefusal('the school changed since version 3: it is at version 4, saved by Мария')
		).toBe('Междувременно училището е променено от Мария.');
		expect(sayRefusal('the school changed since version 3: it is at version 4')).toContain(
			'другаде'
		);
		expect(sayRefusal('something new')).toBeNull();
	});

	it('keeps the server’s words only where nothing better is known', () => {
		expect(failureText(new ApiFailure(400, 'something new'))).toBe(
			'Сървърът не прие това: something new'
		);
		expect(failureText(new ApiFailure(403, 'not allowed'))).toBe(
			'Нямате права за това действие. Помолете човека, който управлява мрежата.'
		);
		expect(failureText(new Error('Изберете запис.'))).toBe('Изберете запис.');
		// What the browser says to programmers is not shown.
		expect(failureText(new TypeError("reading 'x' of undefined"))).toBe(
			'Нещо се обърка. Презаредете страницата и опитайте пак.'
		);
		expect(failureText(new ApiFailure(409, 'the only platform admin'))).toContain('единственият');
		for (const status of [500, 502, 503]) {
			expect(failureText(new ApiFailure(status, 'Bad Gateway'))).toContain('Опитайте след малко');
		}
		expect(failureText(new ApiFailure(0, 'Failed to fetch'))).toContain('Няма връзка');
	});
});
