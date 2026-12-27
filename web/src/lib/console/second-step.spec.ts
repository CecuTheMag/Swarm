import { describe, expect, it } from 'vitest';
import { appLink, grouped } from './second-step.ts';

describe('the second step at sign-in', () => {
	it('gives the app the account and the key', () => {
		const link = new URL(appLink('ana+1@school.bg', 'MZXW6YTB'));
		expect(link.protocol).toBe('otpauth:');
		expect(decodeURIComponent(link.pathname)).toMatch(/Рояк:ana\+1@school\.bg$/);
		expect(link.searchParams.get('secret')).toBe('MZXW6YTB');
		expect(link.searchParams.get('issuer')).toBe('Рояк');
	});

	it('writes the key in fours', () => {
		expect(grouped('ABCDEFGHIJ')).toBe('ABCD EFGH IJ');
		expect(grouped('ABCDEFGH')).toBe('ABCD EFGH');
	});
});
