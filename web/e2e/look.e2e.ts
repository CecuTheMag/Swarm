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

// Spec 0037: the home page leads with what a school uses, and promises nothing to come.
test('the home page names the timetable and speech first, and leads to the guide', async ({
	page
}) => {
	await page.goto('/');
	const uses = page.locator('.uses h3');
	await expect(uses.nth(0)).toContainText('разписание');
	await expect(uses.nth(1)).toContainText('Запис в текст');
	await expect(page.locator('main')).not.toContainText('скоро');
	await page.getByRole('link', { name: 'Как се добавя кабинет' }).click();
	await expect(page).toHaveURL('/guide#app');
	// WebKit on a two-core runner drew a frame every two seconds here (run 52014031283).
	await expect(page.locator('#app')).toBeInViewport({ timeout: 30_000 });
});

// WebKit on a slow runner once took the click and never changed the page (run 52094029249).
test('a link opens its page even when the browser never draws the cross-fade', async ({ page }) => {
	await page.addInitScript(() => {
		document.startViewTransition = (() => ({})) as unknown as Document['startViewTransition'];
	});
	await page.goto('/');
	await page.getByRole('link', { name: 'Как се добавя кабинет' }).click();
	await expect(page).toHaveURL('/guide#app');
	await expect(page.locator('#app')).toBeInViewport({ timeout: 30_000 });
});

// On a slow computer a section that rose into view moved its link from under the pointer
// between the press and the release: the click went to the card (run 52014031283 and later).
test('a link stays under the pointer while its section appears', async ({ page }) => {
	await page.goto('/');
	const link = page.getByRole('link', { name: 'Как се добавя кабинет' });
	const place = () => link.evaluate((a) => a.getBoundingClientRect().top + scrollY);
	const card = page.locator('.schools');
	await expect(card).not.toHaveClass(/revealed/);
	const before = await place();
	await card.evaluate((c) => c.classList.add('revealed'));
	await expect(card).toHaveCSS('opacity', '1');
	expect(Math.abs((await place()) - before)).toBeLessThan(1);
});

test('the guide adds a lab with the app, and keeps the command line folded away', async ({
	page
}) => {
	await page.goto('/guide');
	const app = page.locator('#app');
	await expect(app.getByRole('link', { name: 'Приложение за компютър' })).toHaveAttribute(
		'href',
		'/download'
	);
	const command = app.getByText('swarm-agent install --join КОД');
	await expect(command).toBeHidden();
	await app.locator('summary').click();
	await expect(command).toBeVisible();
});

// Spec 0050. Chromium and Firefox come here without H.264, which people's browsers have.
test('the guide shows how, in the language of the page', async ({ page, browserName }) => {
	await page.goto('/guide');
	const videos = page.getByTestId('how-to');
	await expect(videos).toHaveCount(3);
	for (const video of await videos.all()) {
		const src = (await video.getAttribute('src'))!;
		expect(src).toContain('.bg.mp4');
		const part = await page.request.get(src, { headers: { range: 'bytes=0-99' } });
		expect(part.status()).toBe(206);
		expect(part.headers()['content-type']).toBe('video/mp4');
		expect((await page.request.get((await video.getAttribute('poster'))!)).ok()).toBe(true);
	}
	if (browserName !== 'webkit' || process.platform !== 'darwin') return;
	const time = () => videos.first().evaluate((v: HTMLVideoElement) => v.currentTime);
	await videos.first().evaluate((v: HTMLVideoElement) => v.play());
	await expect.poll(time).toBeGreaterThan(1);
});
