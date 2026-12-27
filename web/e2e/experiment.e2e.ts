// Spec 0063: the same calculation with many settings, from the first page of a network to a
// chart and a file for Excel.

import { readFile } from 'node:fs/promises';
import { expect, test } from '@playwright/test';
import { problems } from './a11y.ts';
import { createNetwork, deleteNetwork } from './submit.ts';

const XLSX = 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';

test('a pendulum let go from many angles: a table, Excel, the devices, a chart', async ({
	page,
	browser
}) => {
	test.setTimeout(180_000);
	const { url, link } = await createNetwork(page, 'Час по физика');
	await page.getByTestId('wish').filter({ hasText: 'Направи опит' }).click();
	await page.getByTestId('experiment-pendulum').check();
	await expect(page.getByTestId('row-count')).toHaveText('35');

	// A series of its own, with the length set in the first row.
	await page.getByLabel('Дължина, ред 1', { exact: true }).fill('2,5');
	await page.getByTestId('series-from').fill('10');
	await page.getByTestId('series-to').fill('170');
	await page.getByTestId('series-count').fill('9');
	await page.getByTestId('series-fill').click();
	await expect(page.getByTestId('setting-row')).toHaveCount(9);
	await expect(page.getByLabel('Дължина, ред 9')).toHaveValue('2,5');
	await expect(page.getByLabel('Начален ъгъл, ред 9')).toHaveValue('170');

	// A row out of its limits is named, and nothing can start.
	await page.getByLabel('Начален ъгъл, ред 3').fill('200');
	await expect(page.getByTestId('wrong-rows')).toHaveText('Ред 3: „Начален ъгъл“ е от 1 до 179.');
	await expect(page.getByTestId('start')).toBeDisabled();
	await page.getByLabel('Начален ъгъл, ред 3').fill('50');
	await expect(page.getByTestId('start')).toBeEnabled();

	// Out to Excel and back; a file of something else is refused and changes nothing.
	const download = page.waitForEvent('download');
	await page.getByTestId('table-excel').click();
	const buffer = await readFile(await (await download).path());
	await page
		.getByTestId('table-file')
		.setInputFiles({ name: 'друго.csv', mimeType: 'text/csv', buffer: Buffer.from('а;б\n1;2\n') });
	await expect(page.getByTestId('table-errors')).toContainText('Липсват колони „Дължина, m“');
	await expect(page.getByTestId('setting-row')).toHaveCount(9);
	await page.getByRole('button', { name: 'Махни ред 1', exact: true }).click();
	await expect(page.getByTestId('setting-row')).toHaveCount(8);
	await page
		.getByTestId('table-file')
		.setInputFiles({ name: 'Махало.xlsx', mimeType: XLSX, buffer });
	await expect(page.getByTestId('setting-row')).toHaveCount(9);
	await expect(page.getByTestId('table-errors')).toHaveCount(0);

	await page.getByTestId('start').click();
	await expect(page).toHaveURL(/\/jobs\/[0-9a-f-]+\/experiment$/);
	const experiment = page.getByTestId('experiment');
	await expect(experiment).toContainText('0 от 9 реда');

	// Two devices: every row is computed on both and the results compared.
	const devices = [await browser.newContext(), await browser.newContext()];
	for (const context of devices) {
		const device = await context.newPage();
		await device.goto(link);
		await device.getByRole('button', { name: 'Включи се' }).click();
	}
	await expect(experiment).toHaveAttribute('data-status', 'done', { timeout: 90_000 });
	for (const context of devices) await context.close();
	// What it took (spec 0066); here one answer per row is enough.
	const took = page.getByTestId('took');
	await expect(took.getByRole('heading')).toHaveText('Какво отне', { timeout: 15_000 });
	await expect(took.locator('dl')).toContainText(/Отговори\s*9/);
	await took.getByText('Кой компютър колко работи').click();
	await expect(took.locator('tbody tr').first()).toContainText('под секунда');

	// 2.5 m from 170°: exactly 7.73734 s, by the elliptic integral.
	const last = page.getByTestId('results').getByRole('row').last();
	await expect(last.getByRole('cell').first()).toHaveText('170');
	await expect(last.getByRole('cell').nth(1)).toHaveText('7,7373');
	await expect(page.getByTestId('result-chart').locator('.dot')).toHaveCount(9);
	await page.getByTestId('chart-y').selectOption({ label: 'Разлика, %' });
	await expect(page.getByRole('img', { name: 'Разлика, % според „Начален ъгъл“' })).toBeVisible();
	await page.getByTestId('chart-row').selectOption({ label: 'Ред 9: Начален ъгъл 170' });
	await expect(page.getByRole('img', { name: /^Ъгъл във времето\. Ред 9/ })).toBeVisible();
	expect(await problems(page)).toEqual([]);

	const results = page.waitForEvent('download');
	await page.getByTestId('results-excel').click();
	expect((await results).suggestedFilename()).toBe('Махало.xlsx');

	// Nothing runs off a phone's side, and the list leads back here.
	await page.setViewportSize({ width: 320, height: 640 });
	expect(
		await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
	).toBeLessThanOrEqual(0);
	await page.goto(`${url}/jobs`);
	await page.getByTestId('experiment-link').click();
	await expect(page.getByTestId('experiment')).toHaveAttribute('data-status', 'done');

	// The program is the network's now: a second run finds it there.
	await page.goto(`${url}/start/experiment`);
	await page.getByTestId('experiment-savings').check();
	await page.getByTestId('start').click();
	await expect(page).toHaveURL(/\/experiment$/);
	await expect(page.getByTestId('experiment')).toContainText('0 от 40 реда');
	await deleteNetwork(page, url);
});
