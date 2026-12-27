import { expect, test } from '@playwright/test';
import { problems } from './a11y.ts';
import { signIn } from './submit.ts';

// Spec 0053 in the browser: who changed what, for a network and for the platform.

test('an administrator sees who changed what', async ({ page }, testInfo) => {
	await signIn(page);
	const name = `Промени ${testInfo.project.name} ${Date.now()}`;
	const headers = { origin: new URL(page.url()).origin };
	const made = await page.request.post('/api/networks', { data: { name }, headers });
	const { id } = (await made.json()) as { id: string };
	await page.request.patch(`/api/networks/${id}`, { data: { max_power: 50 }, headers });
	// More than one page of them.
	for (let i = 0; i < 52; i++) {
		const key = await page.request.post(`/api/networks/${id}/keys`, {
			data: { label: `Ключ ${i}` },
			headers
		});
		expect(key.ok()).toBe(true);
	}

	await page.goto(`/app/n/${id}/changes`);
	const lines = page.getByTestId('changes').getByRole('listitem');
	await expect(lines).toHaveCount(50);
	await expect(lines.first()).toContainText('admin създаде API ключ „Ключ 51“');
	await expect(
		page.getByRole('navigation', { name: 'Раздели на мрежата' }).getByRole('link', {
			name: 'Промени'
		})
	).toHaveAttribute('aria-current', 'page');
	expect(await problems(page)).toEqual([]);

	await page.getByTestId('changes-older').focus();
	await page.keyboard.press('Enter');
	await expect(lines).toHaveCount(54);
	await expect(lines.nth(52)).toContainText('промени правилата: колко мощност се ползва');
	await expect(lines.last()).toContainText('създаде мрежата');
	await expect(page.getByTestId('changes-older')).toHaveCount(0);

	// Deleting the network is the platform's to remember.
	expect((await page.request.delete(`/api/networks/${id}`, { headers })).ok()).toBe(true);
	await page.goto('/app/admin');
	await page.getByRole('link', { name: 'Виж промените' }).click();
	await expect(page.getByTestId('changes')).toContainText(`изтри мрежата „${name}“`);
	expect(await problems(page)).toEqual([]);
});
