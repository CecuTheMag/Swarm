import { expect, test } from '@playwright/test';
import { createNetwork, deleteNetwork } from './submit.ts';

// Spec 0038: finished jobs are put away, found again, brought back and deleted. No device
// is needed: a stopped job is a finished one.
test('old jobs are put away, brought back and deleted', async ({ page }) => {
	await createNetwork(page, 'Стари задачи');
	const network = page.url().split('/').pop();
	const create = async (seed: number) => {
		const res = await page.request.post(`/api/networks/${network}/jobs`, {
			headers: { origin: new URL(page.url()).origin },
			data: { template: 'pi', params: { units: 1, samples_per_unit: 65536, seed } }
		});
		expect(res.status()).toBe(201);
		return ((await res.json()) as { id: string }).id;
	};
	const ids = [await create(1), await create(2), await create(3)];
	await page.goto(`${page.url()}/jobs`);
	const list = page.getByTestId('job');
	const row = (id: string) => page.locator(`[data-job-id="${id}"]`);
	await expect(list).toHaveCount(3);

	// A running job is stopped first: until then there is nothing to put away.
	await expect(page.getByTestId('hide-job')).toHaveCount(0);
	for (const id of ids) {
		await row(id).getByTestId('stop-job').click();
		await row(id).getByTestId('stop-job').click();
		await expect(row(id)).toContainText('спряна');
	}

	await row(ids[0]).getByTestId('hide-job').click();
	await expect(list).toHaveCount(2);
	await page.getByTestId('hidden-jobs').click();
	const hidden = page.getByTestId('hidden-list').getByTestId('job');
	await expect(hidden).toHaveCount(1);
	await hidden.getByTestId('unhide-job').click();
	await expect(hidden).toHaveCount(0);
	await expect(list).toHaveCount(3);

	// All the stopped ones at once, in two taps.
	await page.getByTestId('hide-failed').click();
	await page.getByTestId('hide-failed').click();
	await expect(hidden).toHaveCount(3);
	await expect(list).toHaveCount(3);

	// For good, in two taps; it stays gone after a reload.
	await row(ids[1]).getByTestId('delete-job').click();
	await expect(hidden).toHaveCount(3);
	await row(ids[1]).getByTestId('delete-job').click();
	await expect(hidden).toHaveCount(2);
	await page.reload();
	await expect(page.getByText('Няма задачи.')).toBeVisible();
	await page.getByTestId('hidden-jobs').click();
	await expect(hidden).toHaveCount(2);

	// A page of a deleted job says so.
	await page.goto(`/app/n/${network}/jobs/${ids[1]}`);
	await expect(page.getByRole('heading', { name: 'не е намерена' })).toBeVisible();

	await deleteNetwork(page, `/app/n/${network}`);
});
