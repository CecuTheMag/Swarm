import { expect, test, type Page } from '@playwright/test';
import { createNetwork, deleteNetwork } from './submit.ts';

// Spec 0043: the console starts from what a person wants. As a new person sees it: nothing
// kept in the browser, so the simple view.
test.use({ storageState: { cookies: [], origins: [] } });

/** A WAV file of `seconds` of a tone. */
function wav(seconds: number): Buffer {
	const rate = 16_000;
	const size = seconds * rate * 2;
	const out = Buffer.alloc(44 + size);
	out.write('RIFF', 0);
	out.writeUInt32LE(36 + size, 4);
	out.write('WAVEfmt ', 8);
	out.writeUInt32LE(16, 16);
	out.writeUInt16LE(1, 20);
	out.writeUInt16LE(1, 22);
	out.writeUInt32LE(rate, 24);
	out.writeUInt32LE(rate * 2, 28);
	out.writeUInt16LE(2, 32);
	out.writeUInt16LE(16, 34);
	out.write('data', 36);
	out.writeUInt32LE(size, 40);
	for (let i = 0; i < seconds * rate; i++) {
		out.writeInt16LE(Math.round(8000 * Math.sin(i / 7)), 44 + i * 2);
	}
	return out;
}

const tabs = (page: Page) => page.getByRole('navigation', { name: 'Раздели на мрежата' });
const wish = (page: Page, name: string) => page.getByTestId('wish').filter({ hasText: name });
const sideways = (page: Page) =>
	page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);

test('four sections and six choices; the rest is one button away and stays', async ({ page }) => {
	const { url } = await createNetwork(page, 'Начало');
	await expect(tabs(page).getByRole('link')).toHaveText(['Начало', 'Задачи', 'Компютри', 'Хора']);
	await expect(page.getByTestId('wish')).toHaveCount(6);

	// An address leads to its section, which is then among the tabs.
	await page.goto(`${url}/rules`);
	await expect(tabs(page).getByRole('link', { name: 'Правила' })).toHaveAttribute(
		'aria-current',
		'page'
	);
	await page.goto(url);
	await expect(tabs(page).getByRole('link')).toHaveCount(4);

	await page.getByTestId('full-view').click();
	await expect(tabs(page).getByRole('link', { name: 'Програми' })).toBeVisible();
	await page.reload();
	await expect(tabs(page).getByRole('link', { name: 'Програми' })).toBeVisible();
	await page.getByTestId('full-view').click();
	await expect(tabs(page).getByRole('link')).toHaveCount(4);
	await deleteNetwork(page, url);
});

test('a timetable in two clicks: it says what it waits for, and stops when it is there', async ({
	page,
	browser
}) => {
	test.setTimeout(180_000);
	const { url, link } = await createNetwork(page, 'Разписание');
	await wish(page, 'Направи разписание').click();
	const ready = page.getByTestId('ready');
	await expect(ready).toHaveAttribute('data-obstacle', 'none_connected');
	await expect(ready.getByRole('link', { name: 'Добави компютри' })).toBeVisible();
	await page.getByTestId('start').click();

	// Its own page, not the list.
	await expect(page).toHaveURL(/\/jobs\/[0-9a-f-]+\/timetable$/);
	await expect(page.getByTestId('timetable-job')).toBeVisible();
	await expect(ready).toHaveAttribute('data-obstacle', 'none_connected');

	const context = await browser.newContext();
	const device = await context.newPage();
	await device.goto(link);
	await device.getByRole('button', { name: 'Включи се' }).click();
	await expect(ready).toHaveCount(0, { timeout: 60_000 });
	await context.close();
	await deleteNetwork(page, url);
});

test('texts: a task, the example, one button', async ({ page }) => {
	const { url } = await createNetwork(page, 'Текстове');
	await wish(page, 'Обработи текстове с ИИ').click();
	await expect(page.getByTestId('start')).toBeDisabled();
	await page.getByTestId('example').click();
	await expect(page.getByTestId('count')).toHaveText('2 текста.');
	// No computer has the larger model: the small one, and only what it can do (spec 0067).
	await expect(page.getByTestId('model-small')).toBeChecked();
	await page.getByRole('button', { name: 'Обобщи' }).click();
	await expect(page.getByTestId('large-only')).toBeVisible();
	await expect(page.getByTestId('start')).toBeDisabled();
	await page.getByRole('button', { name: 'Преведи на български' }).click();
	await expect(page.getByTestId('large-only')).toHaveCount(0);
	await page.getByTestId('start').click();
	await expect(page).toHaveURL(/\/answers$/);
	await expect(page.getByText('Училищната библиотека')).toBeVisible();
	await expect(page.getByTestId('ready')).toHaveAttribute('data-obstacle', 'none_connected');
	await deleteNetwork(page, url);
});

test('texts: the larger model, where a computer has it', async ({ page }) => {
	const { url } = await createNetwork(page, 'Голям модел');
	// The answer of a network with such a computer; its work is tested in the coordinator.
	await page.route(/\/ready\?template=chat/, async (route) => {
		const answer = await (await route.fetch()).json();
		await route.fulfill({ json: { ...answer, able: 1, connected: 1, obstacle: null } });
	});
	await page.goto(`${url}/start/texts`);
	await expect(page.getByTestId('model-large')).toBeChecked();
	await page.setViewportSize({ width: 320, height: 640 });
	expect(await sideways(page)).toBeLessThanOrEqual(0);
	await page.getByRole('button', { name: 'Въпроси за тест' }).click();
	await page.getByTestId('example').click();
	const asked = page.waitForRequest((r) => r.method() === 'POST' && r.url().endsWith('/jobs'));
	await page.getByTestId('start').click();
	const job = (await asked).postDataJSON();
	expect(job.template).toBe('chat');
	expect(job.params.prompts).toHaveLength(2);
	await expect(page).toHaveURL(/\/answers$/);
	await expect(page.getByText('Училищната библиотека')).toBeVisible();
	await expect(page.getByTestId('ready')).toContainText('големия модел');
	await page.goto(`${url}/jobs`);
	await expect(page.getByTestId('answers-link')).toBeVisible();
	await deleteNetwork(page, url);
});

test('a recording: its length is said before it is sent', async ({ page }) => {
	const { url } = await createNetwork(page, 'Записи');
	await wish(page, 'Превърни запис в текст').click();
	await expect(page.getByTestId('start')).toBeDisabled();
	await page.getByTestId('recording').setInputFiles({
		name: 'бележки.txt',
		mimeType: 'text/plain',
		buffer: Buffer.from('не е звук')
	});
	await expect(page.getByRole('alert')).toContainText('не може да отвори');
	await expect(page.getByTestId('start')).toBeDisabled();
	await page
		.getByTestId('recording')
		.setInputFiles({ name: 'урок.wav', mimeType: 'audio/wav', buffer: wav(40) });
	await expect(page.getByTestId('recording-length')).toHaveText('урок.wav · 0:40');
	// Nothing leaves the browser before the question about those who are heard (spec 0055).
	const sent: string[] = [];
	page.on('request', (r) => {
		if (r.method() === 'POST') sent.push(new URL(r.url()).pathname);
	});
	await page.getByTestId('start').click();
	await expect(page.getByRole('alert')).toContainText('хората в записа са съгласни');
	expect(sent.filter((path) => path.endsWith('/recordings'))).toEqual([]);
	await page.getByTestId('agreed').check();
	await page.getByTestId('start').click();
	await expect(page).toHaveURL(/\/transcript$/, { timeout: 30_000 });
	await expect(page.getByTestId('transcript')).toContainText('урок.wav');
	await deleteNetwork(page, url);
});

test('nothing is cut off on a small phone, and the keyboard is enough', async ({ page }) => {
	await page.setViewportSize({ width: 320, height: 640 });
	const { url } = await createNetwork(page, 'Телефон');
	expect(await sideways(page)).toBeLessThanOrEqual(0);
	for (const what of ['timetable', 'recording', 'texts', 'experiment', 'protein']) {
		await page.goto(`${url}/start/${what}`);
		await expect(page.getByTestId('ready')).toBeVisible();
		expect(await sideways(page), what).toBeLessThanOrEqual(0);
	}
	await page.goto(`${url}/start/timetable`);
	await page.getByTestId('sample').focus();
	await page.keyboard.press('Space');
	await expect(page.getByTestId('start')).toBeEnabled();
	await page.keyboard.press('Enter');
	await expect(page).toHaveURL(/\/jobs\/[0-9a-f-]+\/timetable$/);
	await expect(page.getByTestId('timetable-job')).toBeVisible();
	await deleteNetwork(page, url);
});

// Spec 0047: whatever goes wrong is said in words, with what to do.
test('without a connection the page says so, and the work can be sent again', async ({
	page,
	context
}) => {
	const { url } = await createNetwork(page, 'Без връзка');
	await page.goto(`${url}/start/timetable`);
	await page.getByTestId('sample').check();
	await context.setOffline(true);
	await page.getByTestId('start').click();
	await expect(page.getByRole('alert')).toHaveText(
		'Няма връзка със сървъра. Проверете интернета и опитайте пак.'
	);
	await context.setOffline(false);
	await page.getByTestId('start').click();
	await expect(page).toHaveURL(/\/jobs\/[0-9a-f-]+\/timetable$/);
	await deleteNetwork(page, url);
});

test('a sample recording is one click away', async ({ page }) => {
	const { url } = await createNetwork(page, 'Примерен запис');
	await page.goto(`${url}/start/recording`);
	await page.getByTestId('example').click();
	await expect(page.getByTestId('recording-length')).toHaveText(/^Примерен запис · 0:0\d$/);
	await expect(page.getByTestId('agreed')).toHaveCount(0);
	await page.getByTestId('start').click();
	await expect(page).toHaveURL(/\/transcript$/);
	await deleteNetwork(page, url);
});
