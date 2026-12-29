import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { sayTrouble } from './trouble.ts';

const WS = readFileSync(
	new URL('../../../../crates/coordinator/src/ws.rs', import.meta.url),
	'utf8'
);
const constant = (name: string) =>
	WS.match(new RegExp(`const ${name}: &str\\s*=\\s*"([^"]+)"`))![1];

describe('why a device does not help', () => {
	it('is said for each refusal that a person can do something about', () => {
		expect(sayTrouble(constant('BLOCKED'))).toContain('блокирано');
		expect(sayTrouble(constant('REMOVED'))).toContain('премахнато');
		expect(sayTrouble(constant('UNKNOWN_NETWORK'))).toContain('Няма такава мрежа');
		expect(sayTrouble('GPU device lost: unknown')).toContain('Графичният процесор');
	});

	it('is never the raw message', () => {
		for (const raw of ['internal error', 'idle timeout', 'lease limit reached', 'x is undefined'])
			expect(sayTrouble(raw)).toMatch(/^Нещо се обърка/);
	});
});
