import { describe, expect, it } from 'vitest';
import type { AuditSample } from '#lib/protocol/AuditSample.ts';
import { sameAnswer, unsupported } from './audit.ts';

describe('sameAnswer', () => {
	it('accepts equal numbers, text, lists and objects, whatever the key order', () => {
		expect(sameAnswer({ inside: 7 }, { inside: 7 })).toBe(true);
		expect(sameAnswer({ a: 1, b: [1, 2, { c: 'x' }] }, { b: [1, 2, { c: 'x' }], a: 1 })).toBe(true);
		expect(sameAnswer(null, null)).toBe(true);
	});

	it('refuses a single changed number, even by one', () => {
		expect(sameAnswer({ inside: 7 }, { inside: 8 })).toBe(false);
		expect(sameAnswer({ curve: [1, 2, 3] }, { curve: [1, 2, 4] })).toBe(false);
	});

	it('refuses different shapes', () => {
		expect(sameAnswer({ a: 1 }, { a: 1, b: 2 })).toBe(false);
		expect(sameAnswer({ a: 1, b: 2 }, { a: 1 })).toBe(false);
		expect(sameAnswer([1, 2], [1, 2, 3])).toBe(false);
		expect(sameAnswer([1], { 0: 1 })).toBe(false);
		expect(sameAnswer({ a: 1 }, { b: 1 })).toBe(false);
		expect(sameAnswer(1, '1')).toBe(false);
		expect(sameAnswer(null, 0)).toBe(false);
	});
});

describe('unsupported', () => {
	const sample = (template: string): AuditSample => ({
		job_id: 'j',
		unit_id: 'u',
		template,
		version: 1,
		sha256: 'h',
		params: {},
		output: {}
	});

	it('lets the integer templates through and names the others', () => {
		expect(unsupported(sample('pi'))).toBeNull();
		expect(unsupported(sample('nn'))).toBeNull();
		expect(unsupported(sample('pt'))).toMatch(/pt/);
	});
});
