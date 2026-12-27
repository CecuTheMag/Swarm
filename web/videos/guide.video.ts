import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { expect, test, type Browser, type Page } from '@playwright/test';
import { signIn } from '../e2e/submit.ts';
import { Recorder } from './recorder.ts';

// The guide's videos (spec 0050): what is done, and what is written below it, in both
// languages. `just videos` records them all; `just videos -g texts` one of them.

type Lang = 'bg' | 'en';

const NAMES = {
	bg: { person: 'Мария Петрова', network: 'Кабинет 12' },
	en: { person: 'Maria Petrova', network: 'Room 12' }
};

async function visitor(browser: Browser, lang: Lang) {
	const context = await browser.newContext({ locale: lang === 'bg' ? 'bg-BG' : 'en-GB' });
	await context.addCookies([{ name: 'swarm-lang', value: lang, url: 'http://royak.example' }]);
	return context.newPage();
}

/** A new person with a new network, on its first page; and how to add devices to it. */
async function stage(browser: Browser, lang: Lang) {
	const { person, network } = NAMES[lang];
	const email = `maria${Math.floor(Date.now() / 1000) % 1000}@example.org`;
	const admin = await (await browser.newContext()).newPage();
	await signIn(admin);
	const token = await admin.evaluate(
		async ({ email, person }) => {
			const send = (path: string, body?: unknown) =>
				fetch(path, {
					method: 'POST',
					headers: { 'content-type': 'application/json' },
					body: body && JSON.stringify(body)
				});
			await send('/api/access-requests', { kind: 'access', email, name: person, note: '' });
			const asked = await (await fetch('/api/admin/access-requests')).json();
			const { id } = asked.find((r: { email: string }) => r.email === email);
			const link = await send(`/api/admin/access-requests/${id}/link`);
			return (await link.json()).token as string;
		},
		{ email, person }
	);
	await admin.context().close();

	const page = await visitor(browser, lang);
	await page.goto(`/invite/${token}`);
	await page.getByTestId('invite-name').fill(person);
	await page.getByTestId('invite-password').fill(`video ${token}`);
	await page.locator('form button[type=submit]').click();
	await page.waitForURL(/\/app$/);
	await page.getByTestId('new-network-name').fill(network);
	await page.getByTestId('new-network-name').press('Enter');
	await expect(page.getByTestId('network-title')).toHaveText(network);
	const url = page.url();
	const link = await page.getByTestId('join-link').inputValue();

	const device = async () => {
		const other = await visitor(browser, lang);
		await other.goto(link);
		await other.locator('main button').first().click();
		await expect(other.getByTestId('status')).toHaveAttribute('data-status', /waiting|computing/);
		return other;
	};
	return { page, url, link, device };
}

/** Records `scene` and makes its video for the site. */
async function film(name: string, lang: Lang, scene: (r: Recorder) => Promise<void>) {
	const folder = `videos/out/${name}.${lang}`;
	const recorder = new Recorder(folder);
	try {
		await scene(recorder);
		await recorder.end();
	} finally {
		recorder.stop();
	}
	mkdirSync('static/videos', { recursive: true });
	const made = execFileSync('swift', [
		'-suppress-warnings',
		'videos/compose.swift',
		folder,
		`${folder}/video.mp4`,
		`${folder}/still.jpg`
	]);
	console.log(`${name}.${lang}: ${made.toString().trim()}`);
	copyFileSync(`${folder}/video.mp4`, `static/videos/${name}.${lang}.mp4`);
	copyFileSync(`${folder}/still.jpg`, `static/videos/${name}.${lang}.jpg`);
}

const wish = (page: Page, n: number) => page.getByTestId('wish').nth(n);

for (const lang of ['bg', 'en'] as const) {
	const say = (bg: string, en: string) => (lang === 'bg' ? bg : en);

	test(`add ${lang}`, async ({ browser }) => {
		const { page, link } = await stage(browser, lang);
		const other = await visitor(browser, lang);
		await other.goto(link);
		await expect(other.locator('main button').first()).toBeEnabled();
		await page.reload();
		await expect(page.getByTestId('join-link')).toBeVisible();
		await film('add', lang, async (r) => {
			await r.on(page);
			await r.say(
				say(
					'Всеки компютър и телефон може да помага. Не се инсталира нищо.',
					'Every computer and phone can help. Nothing to install.'
				)
			);
			await r.click(wish(page, 3));
			await r.hold(900);
			await r.show(page.getByTestId('join-qr'));
			r.poster();
			await r.say(
				say(
					'С телефон сканирайте кода. За компютър копирайте връзката.',
					'With a phone, scan the code. For a computer, copy the link.'
				)
			);
			await r.click(page.locator('#add button').first());
			await r.hold(1200);
			await r.pause();

			await r.on(other);
			await r.say(say('Отворете я на другия компютър…', 'Open it on the other computer…'), 1600);
			await r.say(say('…и натиснете „Включи се“.', '…and press “Join”.'), 700);
			await r.click(other.locator('main button').first());
			await expect(other.getByTestId('status')).toHaveAttribute('data-status', /waiting|computing/);
			await r.say(
				say(
					'Готово. Той чака задача и спира, щом затворите страницата.',
					'Done. It waits for a job, and stops when you close the page.'
				),
				2200
			);
			await r.pause();

			await page.evaluate(() => scrollTo(0, 0));
			await r.on(page);
			await r.say(
				say(
					'Всички компютри на мрежата се виждат в „Компютри“.',
					'Every computer of the network is listed under “Computers”.'
				)
			);
			await r.click(page.locator('nav a[href$="/devices"]').first());
			await page.getByTestId('device-row').first().waitFor();
			await r.point(page.getByTestId('device-row').first());
		});
	});

	test(`timetable ${lang}`, async ({ browser }) => {
		const { page, device } = await stage(browser, lang);
		for (let i = 0; i < 3; i++) await device();
		await page.reload();
		await film('timetable', lang, async (r) => {
			await r.on(page);
			await r.say(say('Изберете „Направи разписание“.', 'Choose “Make a timetable”.'));
			await r.click(wish(page, 0));
			await page.getByTestId('sample').waitFor();
			await r.say(
				say(
					'Опитайте с примерното училище или внесете своето от Excel.',
					'Try the example school, or bring in your own from Excel.'
				)
			);
			await r.click(page.getByTestId('sample'));
			await r.hold(600);
			await r.click(page.getByTestId('start'));
			await page.getByTestId('timetable-job').waitFor();
			await r.say(
				say(
					'Компютрите на мрежата търсят едновременно.',
					'The computers of the network search together.'
				)
			);
			await r.faster(() =>
				expect(page.getByTestId('edit-timetable')).toBeVisible({ timeout: 600_000 })
			);
			await r.say(
				say('Готово: без съвпадения и без нарушени правила.', 'Done: no clashes, no broken rules.')
			);
			await r.point(page.getByTestId('timetable-valid'));
			await r.show(page.getByTestId('timetable-grid').first(), 'start');
			await r.hold(900);
			r.poster();
			await r.say(say('Вижте го по паралелки или по учители.', 'See it by class or by teacher.'));
			await r.click(page.getByTestId('view-teachers'));
			await r.hold(1500);
			await r.say(
				say(
					'Изтеглете го за Excel или го отпечатайте за учителската стая.',
					'Download it for Excel, or print it for the staff room.'
				)
			);
			await r.click(page.getByTestId('save-excel'));
		});
	});

	test(`recording ${lang}`, async ({ browser }) => {
		const { page, device } = await stage(browser, lang);
		await device();
		await device();
		await page.reload();
		await film('recording', lang, async (r) => {
			await r.on(page);
			await r.say(
				say('Изберете „Превърни запис в текст“.', 'Choose “Turn a recording into text”.')
			);
			await r.click(wish(page, 1));
			await page.getByTestId('recording').waitFor();
			await r.say(
				say(
					'Отворете запис, запишете сега или опитайте с примера.',
					'Open a recording, record one now, or try the example (in Bulgarian).'
				)
			);
			await r.point(page.getByTestId('recording'));
			await r.hold(500);
			await r.click(page.getByTestId('example'));
			await page.getByTestId('recording-length').waitFor();
			await r.hold(900);
			await r.say(say('Проверете езика и пуснете.', 'Check the language and start.'));
			await r.point(page.locator('main select'));
			await r.hold(500);
			await r.click(page.getByTestId('start'));
			await page.getByTestId('transcript').waitFor();
			await r.say(
				say(
					'Два ваши компютъра слушат записа. Той не напуска мрежата ви.',
					'Two of your computers listen to it. It does not leave your network.'
				)
			);
			await r.faster(() =>
				expect(page.getByTestId('download-word')).toBeVisible({ timeout: 600_000 })
			);
			await r.show(page.getByTestId('said').first());
			r.poster();
			await r.say(
				say('Текстът е готов, с времето до него.', 'The text is ready, with its times.'),
				2200
			);
			await r.say(
				say(
					'Изтеглете го за Word или като субтитри и го прегледайте.',
					'Download it for Word or as subtitles, and read it through.'
				)
			);
			await r.click(page.getByTestId('download-word'));
		});
	});

	// Not in the guide yet: the small model does this badly in Bulgarian (docs/measurements.md).
	test.fixme(`texts ${lang}`, async ({ browser }) => {
		const { page, device } = await stage(browser, lang);
		await device();
		await device();
		await page.reload();
		await film('texts', lang, async (r) => {
			await r.on(page);
			await r.say(say('Изберете „Обработи текстове с ИИ“.', 'Choose “Process texts with AI”.'));
			await r.click(wish(page, 2));
			await page.getByTestId('texts').waitFor();
			await r.say(say('Какво да се направи с всеки текст?', 'What should be done with each text?'));
			await r.click(page.locator('.tasks button').first());
			await r.say(
				say(
					'Поставете текстовете с празен ред между тях или отворете файлове.',
					'Paste the texts with an empty line between them, or open files.'
				)
			);
			await r.click(page.getByTestId('example'));
			await r.hold(1200);
			await r.click(page.getByTestId('start'));
			await page.getByTestId('answers').waitFor();
			await r.say(
				say(
					'Моделът работи на вашите компютри, не при чужда фирма.',
					'The model runs on your computers, not at another company.'
				)
			);
			await r.faster(() =>
				expect(page.getByTestId('download-excel')).toBeVisible({ timeout: 600_000 })
			);
			await r.show(page.getByTestId('answer').first(), 'start');
			await r.hold(400);
			r.poster();
			await r.say(
				say(
					'Готово. Моделът греши понякога: проверете имена, дати и числа.',
					'Done. The model is sometimes wrong: check names, dates and numbers.'
				),
				2500
			);
			await r.say(say('Изтеглете всичко за Excel.', 'Download it all for Excel.'));
			await r.click(page.getByTestId('download-excel'));
		});
	});
}
