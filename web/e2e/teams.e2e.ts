// Spec 0066: a coding team starts with one press on a ready goal, and says what is missing
// when no computer can. The run itself is tested in crates/coordinator/tests/networks.rs.

import { expect, test } from '@playwright/test';
import { problems } from './a11y.ts';
import { createNetwork, deleteNetwork } from './submit.ts';

test('a ready goal starts with one press, or is changed first', async ({ page }) => {
	const { url } = await createNetwork(page, 'Екип');
	await page.goto(`${url}/teams`);
	await expect(page.getByTestId('ready')).toHaveAttribute('data-obstacle', 'none_connected');
	await expect(page.getByTestId('ready')).toContainText('ще чака такъв компютър 10 минути');
	expect(await problems(page)).toEqual([]);

	const calendar = page.getByRole('listitem').filter({ has: page.getByTestId('goal-calendar') });
	await calendar.getByRole('button', { name: 'Промени' }).click();
	await expect(page.getByTestId('team-goal')).toBeFocused();
	await expect(page.getByTestId('team-goal')).toHaveValue(/month_table\(year, month\)/);
	await expect(page.getByTestId('team-tests')).toHaveValue(/def test_weekday/);

	await page.setViewportSize({ width: 320, height: 640 });
	expect(
		await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
	).toBeLessThanOrEqual(0);

	await page.getByTestId('goal-cipher').click();
	await page.waitForURL(/\/teams\/[0-9a-f-]{36}$/);
	await expect(page.getByTestId('team')).toContainText('encode(text, key)');
	await expect(page.getByTestId('ready')).toContainText('Няма включен компютър');
	// Nothing was computed: there is nothing to say of what it took.
	await expect(page.getByTestId('took')).toHaveCount(0);
	expect(await problems(page)).toEqual([]);
	await page.getByRole('button', { name: 'Спри' }).click();
	await page.getByRole('button', { name: 'Да се спре ли работата?' }).click();
	await expect(page.getByTestId('team')).toHaveAttribute('data-status', 'failed');
	await deleteNetwork(page, url);
});
