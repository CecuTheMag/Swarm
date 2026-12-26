import { describe, expect, it } from 'vitest';
import { bytesText, countText } from './storage.ts';

describe('sizes and counts', () => {
	it('are said in the unit people would use', () => {
		expect([0, 999, 1500, 999_700, 1_536_000, 499_000_000, 3_172_000_000].map(bytesText)).toEqual([
			'0 B',
			'999 B',
			'1,5 KB',
			'1 MB',
			'1,5 MB',
			'499 MB',
			'3,2 GB'
		]);
	});
	it('agree with their noun', () => {
		expect(countText(1, 'част', 'части')).toBe('1 част');
		expect(countText(21, 'част', 'части')).toBe('21 части');
		expect(countText(273_046, 'част', 'части')).toMatch(/^273.046 части$/);
	});
});
