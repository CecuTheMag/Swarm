import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { codeOf, FILES, systemOf, VERSION } from './app-release.ts';

describe('the app on the download page', () => {
	it('is the version of desktop/', () => {
		const conf = new URL('../../../desktop/src-tauri/tauri.conf.json', import.meta.url);
		expect(VERSION).toBe(JSON.parse(readFileSync(conf, 'utf8')).version);
		for (const f of Object.values(FILES)) expect(f.url).toContain(`desktop-v${VERSION}/`);
	});

	it('is offered for the system the page is open on', () => {
		expect(systemOf('Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/140')).toBe('windows');
		expect(systemOf('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Safari/605')).toBe('mac');
		expect(systemOf('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Safari/605', 5)).toBe(null);
		expect(systemOf('Mozilla/5.0 (X11; Linux x86_64) Firefox/140')).toBe('linux');
		expect(systemOf('Mozilla/5.0 (Linux; Android 16) Chrome/140 Mobile')).toBe(null);
	});

	it("takes a network's code, and nothing else, from the address", () => {
		expect(codeOf('?code=344tbkag7c')).toBe('344tbkag7c');
		expect(codeOf('?code=%22%3E%3Cscript%3E')).toBe(null);
		expect(codeOf('')).toBe(null);
	});
});
