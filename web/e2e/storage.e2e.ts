import { expect, test } from '@playwright/test';
import { createNetwork, deleteNetwork } from './submit.ts';

// Spec 0039: an owner sees what the jobs take and chooses how long their parts are kept;
// nothing is chosen for them.
test('how long parts are kept is the owner’s choice, off at first', async ({ page }) => {
	await createNetwork(page, 'Място');
	const network = page.url();
	await page.goto(`${network}/rules`);
	const card = page.getByTestId('storage');
	await expect(card.getByTestId('storage-used')).toContainText('0 B');
	await expect(card.getByTestId('keep-all')).toHaveAttribute('aria-pressed', 'true');
	await expect(card.getByTestId('save-keep')).toHaveCount(0);

	// Looking at a choice saves nothing.
	await card.getByTestId('keep-30').click();
	await expect(card.getByTestId('storage-frees')).toContainText('няма какво да се изтрие');
	await page.reload();
	await expect(card.getByTestId('keep-all')).toHaveAttribute('aria-pressed', 'true');

	// Two taps to turn it on, one to turn it off. A double click only asks, turning to
	// something else takes the question back, and there is no hurry to answer it.
	const save = card.getByTestId('save-keep');
	await card.getByTestId('keep-30').click();
	await save.dblclick();
	await expect(save).toContainText('завинаги');
	await card.getByRole('heading').first().click();
	await expect(save).toContainText('30 дни');
	await save.click();
	await page.waitForTimeout(5000);
	await expect(save).toContainText('завинаги');
	await card.getByTestId('save-keep').click();
	await expect(card.getByTestId('save-keep')).toHaveCount(0);
	await page.reload();
	await expect(card.getByTestId('keep-30')).toHaveAttribute('aria-pressed', 'true');
	await card.getByTestId('keep-all').click();
	await card.getByTestId('save-keep').click();
	await expect(card.getByTestId('save-keep')).toHaveCount(0);
	await page.reload();
	await expect(card.getByTestId('keep-all')).toHaveAttribute('aria-pressed', 'true');

	await deleteNetwork(page, network);
});
