import { expect, test, type Page } from '@playwright/test';
import { createNetwork, deleteNetwork } from './submit.ts';

// Spec 0046: the person leaves the job's page and is told when it ends. The browser's own
// notification is replaced by a list, since a headless browser shows none.

type Shown = { title: string; body?: string };
const shown = (page: Page) => page.evaluate(() => (window as never as { shown: Shown[] }).shown);

/** Notifications as this browser would allow or refuse them, kept in `window.shown`. */
const notifications = (page: Page, answer: 'granted' | 'denied') =>
	page.addInitScript((answer) => {
		const list: { title: string; body?: string }[] = [];
		class Fake {
			static permission = sessionStorage.getItem('asked') ? answer : 'default';
			static async requestPermission() {
				sessionStorage.setItem('asked', '1');
				return (Fake.permission = answer);
			}
			onclick = null;
			constructor(title: string, options?: { body?: string }) {
				list.push({ title, body: options?.body });
			}
			close() {}
		}
		Object.assign(window, { Notification: Fake, shown: list });
	}, answer);

const startSample = async (page: Page, url: string) => {
	await page.goto(`${url}/start/timetable`);
	await page.getByTestId('sample').check();
	await page.getByTestId('start').click();
	await expect(page).toHaveURL(/\/jobs\/[0-9a-f-]+\/timetable$/);
	return page.url();
};

test('a job that ends while the person is elsewhere is told once', async ({ page, browser }) => {
	test.setTimeout(180_000);
	await notifications(page, 'granted');
	const { url, link } = await createNetwork(page, 'Известия');
	const job = await startSample(page, url);
	await page.getByTestId('tell-me').click();
	await expect(page.getByTestId('telling')).toContainText('Ще ви известим');

	// Kept across a reload and on another page of the console.
	await page.reload();
	await expect(page.getByTestId('telling')).toBeVisible();
	await page.goto(url);
	const context = await browser.newContext();
	const device = await context.newPage();
	await device.goto(link);
	await device.getByRole('button', { name: 'Включи се' }).click();
	const ended = page.getByTestId('ended');
	await expect(ended).toHaveAttribute('data-how', 'done', { timeout: 120_000 });
	await expect(ended).toContainText('Разписание');
	await expect(page).toHaveTitle(/^Готово: /);
	expect(await shown(page)).toHaveLength(1);
	expect((await shown(page))[0].title).toBe('Готово');

	await ended.getByRole('link', { name: 'Отвори' }).click();
	await expect(page).toHaveURL(job);
	await expect(ended).toHaveCount(0);
	await expect(page).toHaveTitle(/^Разписание/);
	await context.close();
	await deleteNetwork(page, url);
});

test('refused notifications: the console still says it, also for a stopped job', async ({
	page
}) => {
	await notifications(page, 'denied');
	const { url } = await createNetwork(page, 'Без известия');
	const job = await startSample(page, url);
	await page.getByTestId('tell-me').click();
	await expect(page.getByTestId('telling')).toContainText('не пуска известия');
	await page.goto(url);
	const [, network, id] = /n\/([0-9a-f-]+)\/jobs\/([0-9a-f-]+)/.exec(job)!;
	await page.evaluate(
		(path) =>
			fetch(path, {
				method: 'POST',
				headers: { 'content-type': 'application/json' },
				body: '{}'
			}),
		`/api/networks/${network}/jobs/${id}/cancel`
	);
	await expect(page.getByTestId('ended')).toHaveAttribute('data-how', 'stopped', {
		timeout: 20_000
	});
	expect(await shown(page)).toHaveLength(0);
	await page.getByTestId('ended').getByRole('button', { name: 'Затвори' }).click();
	await expect(page.getByTestId('ended')).toHaveCount(0);
	await expect(page).not.toHaveTitle(/^Спряно/);
	await deleteNetwork(page, url);
});
