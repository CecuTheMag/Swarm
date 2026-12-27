// Spec 0064: which protein is this, from the first page of a network to the answer.

import { type Browser, expect, type Page, test } from '@playwright/test';
import { problems } from './a11y.ts';
import { createNetwork, deleteNetwork } from './submit.ts';

/** A network with two devices, at the page that asks which protein it is. */
async function begin(page: Page, browser: Browser) {
	const { url, link } = await createNetwork(page, 'Час по биология');
	const devices = [await browser.newContext(), await browser.newContext()];
	for (const context of devices) {
		const device = await context.newPage();
		await device.goto(link);
		await device.getByRole('button', { name: 'Включи се' }).click();
	}

	await page.getByTestId('wish').filter({ hasText: 'Познай белтъка' }).click();
	const end = async () => {
		for (const context of devices) await context.close();
		await deleteNetwork(page, url);
	};
	return { search: page.getByTestId('alignment'), end };
}

test('a blood sample, among all human proteins', async ({ page, browser }, info) => {
	// Nine parts of millions of letters: seconds on a graphics card or a processor, minutes on
	// a card that GitHub's small machine emulates. It runs everywhere else.
	test.skip(!!process.env.CI && info.project.name === 'webgpu', 'no graphics card');
	test.setTimeout(240_000);
	const { search, end } = await begin(page, browser);
	await expect(page.getByTestId('letters')).toHaveText(/^MVHLTPVEKS/);
	await expect(page.getByTestId('set')).toContainText('UniProt');
	expect(await problems(page)).toEqual([]);
	await page.getByTestId('start').click();
	await expect(page).toHaveURL(/\/jobs\/[0-9a-f-]+\/alignment$/, { timeout: 60_000 });
	await expect(search).toHaveAttribute('data-status', 'done', { timeout: 150_000 });
	const first = page.getByTestId('query-hits').locator('tbody tr').first();
	await expect(first).toContainText('Hemoglobin subunit beta (HBB)');
	// 146 of 147 letters.
	await expect(first.getByTestId('same')).toHaveText('99,3 %');
	await first.getByTestId('show-alignment').click();
	await expect(page.getByTestId('alignment-stats')).toContainText('еднакви 146 от 147');

	await page.getByRole('link', { name: 'Ново търсене' }).click();
	await expect(page.getByTestId('start')).toBeEnabled();
	await end();
});

test('the relatives of the whale, and letters of one’s own', async ({ page, browser }) => {
	test.setTimeout(180_000);
	const { search, end } = await begin(page, browser);
	// Letters of one's own: what is wrong is said, and nothing starts.
	await page.getByTestId('question-own').check();
	await expect(page.getByTestId('start')).toBeDisabled();
	await page.getByTestId('own-letters').fill('ACGTACGTACGT');
	await expect(page.getByTestId('letters-problem')).toContainText('ДНК');
	await expect(page.getByTestId('start')).toBeDisabled();

	// By keyboard: the whale, whose nearest is the pygmy sperm whale.
	await page.getByTestId('question-blood').focus();
	await page.keyboard.press('Space');
	await page.keyboard.press('ArrowDown');
	await expect(page.getByTestId('question-whale')).toBeChecked();
	await page.getByTestId('start').focus();
	await page.keyboard.press('Enter');
	await expect(page).toHaveURL(/\/alignment$/);
	await expect(search).toHaveAttribute('data-status', 'done', { timeout: 90_000 });
	const rows = page.getByTestId('query-hits').locator('tbody tr');
	await expect(rows.nth(0)).toContainText('кашалот');
	await expect(rows.nth(0).getByTestId('same')).toHaveText('100 %');
	await expect(rows.nth(1)).toContainText('малък кашалот');
	await expect(rows.last().getByTestId('same')).toHaveText(/%$/, { timeout: 30_000 });
	expect(await problems(page)).toEqual([]);
	const file = page.waitForEvent('download');
	await page.getByTestId('hits-excel').click();
	expect((await file).suggestedFilename()).toBe('Попадения.xlsx');

	await page.setViewportSize({ width: 320, height: 640 });
	expect(
		await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
	).toBeLessThanOrEqual(0);
	await end();
});
