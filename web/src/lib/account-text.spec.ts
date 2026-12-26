import { describe, expect, it } from 'vitest';
import { linkMessage } from './account-text.ts';

describe('account messages', () => {
	it('gives the admin a message with the link and its end', () => {
		const text = linkMessage('password', 'https://x.test/password/abc', Date.UTC(2026, 11, 28, 9));
		expect(text).toContain('нова парола');
		// It stands in a one-line field: a line break there would glue the next word to the link.
		expect(text).toContain('https://x.test/password/abc Важи');
		expect(text).not.toContain('\n');
		expect(text).toContain('28 декември');
	});
});
