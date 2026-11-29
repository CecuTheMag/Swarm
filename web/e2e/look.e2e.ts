import { expect, test } from '@playwright/test';

// The glass surfaces blur what scrolls under them in every engine. The CSS minifier once
// kept only `-webkit-backdrop-filter` of the pair, which Chromium ignores: the header
// turned see-through on Android phones.
test('glass surfaces blur what is under them', async ({ page }) => {
	await page.goto('/');
	const header = page.locator('header.bar .inner');
	await expect(header).toBeVisible();
	const blur = await header.evaluate((e) => getComputedStyle(e).backdropFilter);
	expect(blur).toContain('blur');
});

// The header's theme switch overrides the system's, and the choice survives a reload
// (applied by app.html before the first paint).
test('the theme switch picks a theme and keeps it', async ({ page }) => {
	await page.emulateMedia({ colorScheme: 'dark' });
	await page.goto('/');
	const html = page.locator('html');
	await expect(html).not.toHaveAttribute('data-theme');
	const bg = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
	const dark = await bg();
	await page.getByTestId('theme-switch').click();
	await expect(html).toHaveAttribute('data-theme', 'light');
	await expect.poll(bg).not.toBe(dark);
	await page.reload();
	await expect(html).toHaveAttribute('data-theme', 'light');
	await page.getByTestId('theme-switch').click();
	await expect(html).toHaveAttribute('data-theme', 'dark');
});

// A missing page is an empty cell of the comb, with a 404 status and a way home.
test('a missing page says so and leads home', async ({ page }) => {
	const res = await page.goto('/no-such-page');
	expect(res?.status()).toBe(404);
	await expect(page.getByRole('heading', { level: 1 })).toContainText('празна');
	await page.getByRole('link', { name: 'Към началото' }).click();
	await expect(page).toHaveURL('/');
});

// The hive's secrets: a typed word reveals one, counted per browser; typing the same
// word into a field does nothing.
test('a secret shows once found and never fires from a field', async ({ page }) => {
	await page.goto('/join');
	await page.getByTestId('join-code-input').fill('bzz');
	await expect(page.locator('.toast')).toHaveCount(0);
	await page.locator('main h1').click();
	await page.keyboard.type('bzz');
	await expect(page.locator('.toast')).toContainText('1 / 6');
	expect(await page.evaluate(() => localStorage.getItem('swarm-secrets'))).toContain('buzz');
});

// Phones never scroll sideways, whatever turns or glows on the page.
for (const width of [320, 375]) {
	test(`the home page fits a ${width} px phone`, async ({ page }) => {
		await page.setViewportSize({ width, height: 800 });
		await page.goto('/');
		for (const y of [0, 2000, 4000, 99999]) {
			await page.evaluate((top) => scrollTo(0, top), y);
			const wide = await page.evaluate(() => document.documentElement.scrollWidth);
			expect(wide).toBeLessThanOrEqual(width);
		}
	});
}
