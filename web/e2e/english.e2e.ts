import { expect, test } from '@playwright/test';

// Spec 0049: the site in English. That no page has Bulgarian left on it is checked with
// everything else about every page, in everyone.e2e.ts.

test('a visitor reads the site in English and goes back', async ({ page }) => {
	await page.goto('/');
	await expect(page.locator('html')).toHaveAttribute('lang', 'bg');
	const other = page.getByTestId('language-switch');
	await expect(other).toHaveText('EN');
	await other.click();

	await expect(page.locator('html')).toHaveAttribute('lang', 'en');
	await expect(page.getByRole('heading', { level: 1 })).toContainText('A supercomputer made of');
	await expect(page).toHaveTitle('Royak · a supercomputer made of the devices around us');
	await expect(page.locator('meta[name=description]')).toHaveAttribute('content', /^Royak turns/);
	const manifest = await page.request.get('/manifest.webmanifest');
	expect(await manifest.json()).toMatchObject({ name: 'Royak', lang: 'en' });

	// The choice holds on the next pages, and refusals are in English too.
	await page.goto('/login');
	await page.getByLabel('Email', { exact: true }).fill('nobody@swarm.test');
	await page.getByLabel('Password', { exact: true }).fill('not the password');
	await page.getByRole('button', { name: 'Sign in', exact: true }).click();
	await expect(page.getByRole('alert')).toHaveText('Wrong email or password.');

	await other.click();
	await expect(page.locator('html')).toHaveAttribute('lang', 'bg');
	await expect(page.getByRole('button', { name: 'Влез' })).toBeVisible();
	expect(await (await page.request.get('/manifest.webmanifest')).json()).toMatchObject({
		name: 'Рояк'
	});
});

test('a device helps from the English page', async ({ page, context, baseURL }) => {
	await context.addCookies([{ name: 'swarm-lang', value: 'en', url: baseURL! }]);
	await page.goto('/worker');
	await page.getByRole('button', { name: 'Join', exact: true }).click();
	await expect(page.getByRole('button', { name: 'Stop', exact: true })).toBeVisible();
	await page.getByRole('button', { name: 'Stop', exact: true }).click();
	await expect(page.getByText('Ready to join')).toBeVisible();
});
