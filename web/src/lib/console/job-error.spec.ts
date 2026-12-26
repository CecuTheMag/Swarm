import { describe, expect, it } from 'vitest';
import { jobError } from './job-error.ts';

// The left sides are what crates/coordinator/src/db.rs writes.
describe('why a job failed', () => {
	it('is said in Bulgarian, with what to do', () => {
		for (const [error, says] of [
			['unit 3 was given out 8 times without a result (last: disconnected)', 'губеха връзка'],
			['unit 0 was given out 8 times without a result (last: failed)', 'никое устройство'],
			['unit 0 was given out 8 times without a result (last: invalid)', 'не мина проверката'],
			['unit 0 was given out 8 times without a result (last: expired)', 'навреме'],
			['results for unit 12 never agreed (5 results)', 'различни отговори'],
			['aggregation failed: missing field `x`', 'не успя да ги събере']
		]) {
			expect(jobError({ error })).toContain(says);
			expect(jobError({ error })).not.toMatch(/unit|aggregation/);
		}
	});
	it('is nothing for a job that went well or was stopped on purpose', () => {
		expect(jobError({ error: null })).toBeNull();
		expect(jobError({ error: 'cancelled' })).toBeNull();
	});
	it('keeps words it does not know', () => {
		expect(jobError({ error: 'disk full' })).toBe('Не завърши: disk full');
	});
});
