import { expect, test } from '@playwright/test';
import { SUBMIT_HEADERS } from './submit.ts';
import type { JobSummary } from '../src/lib/protocol/JobSummary.ts';

// Spec 0021: a visitor's own device recomputes a unit the coordinator accepted and gets
// the same answer, to the last bit.
test('a visitor recomputes an accepted unit and gets the same answer', async ({
	page,
	request
}) => {
	// A worker finishes a small job, so the public network has accepted units.
	// A device below 30 % battery pauses itself (spec 0007), which would stall this test on a
	// laptop that is not charging: the page sees a charged battery instead.
	await page.addInitScript(() => {
		Object.defineProperty(navigator, 'getBattery', {
			value: async () => ({
				charging: true,
				level: 1,
				addEventListener() {},
				removeEventListener() {}
			})
		});
	});
	await page.goto('/worker?background');
	await page.getByRole('button', { name: 'Включи се' }).click();
	await expect(page.getByTestId('status')).toHaveAttribute('data-status', /waiting|computing/, {
		timeout: 30_000
	});
	const res = await request.post('/api/jobs', {
		headers: SUBMIT_HEADERS,
		data: { template: 'pi', params: { units: 2, samples_per_unit: 65536, seed: 7 } }
	});
	expect(res.status()).toBe(201);
	const job = (await res.json()) as JobSummary;
	await expect
		.poll(
			async () => ((await (await request.get(`/api/jobs/${job.id}`)).json()) as JobSummary).status,
			{ timeout: 60_000 }
		)
		.toBe('done');

	await page.goto('/verify');
	const status = page.getByTestId('verify-status');
	await expect(status).toHaveAttribute('data-state', 'same', { timeout: 60_000 });
	await expect(page.getByTestId('verify-recomputed')).toHaveText(
		(await page.getByTestId('verify-accepted').textContent()) ?? 'missing'
	);
	await expect(page.getByTestId('verify-matched')).toHaveText('1 от 1');

	// Another unit, another comparison.
	await page.getByRole('button', { name: 'Друга част' }).click();
	await expect(page.getByTestId('verify-matched')).toHaveText('2 от 2', { timeout: 60_000 });
	await expect(status).toHaveAttribute('data-state', 'same');
});
