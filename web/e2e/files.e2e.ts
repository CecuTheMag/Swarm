import { readFileSync } from 'node:fs';
import { expect, test, type Download, type Page } from '@playwright/test';
import { readXlsx } from '../src/lib/files/xlsx.ts';
import { createNetwork, deleteNetwork } from './submit.ts';

// Spec 0045 in the browser: Excel in and out, and the poster for the door.

const saved = async (page: Page, button: string): Promise<Download> => {
	const [file] = await Promise.all([
		page.waitForEvent('download'),
		page.getByTestId(button).click()
	]);
	return file;
};
// WebKit on Linux writes a space in a suggested name as `_`; Safari keeps it.
const named = (file: Download) => file.suggestedFilename().replaceAll('_', ' ');
const sheets = async (file: Download) => readXlsx(new Uint8Array(readFileSync(await file.path())));

test('a plan comes in from Excel and goes out to it', async ({ page }) => {
	const { url } = await createNetwork(page, 'Файлове');
	await page.goto(`${url}/schools`);

	// The empty table we give is one we take back.
	const template = await saved(page, 'plan-template');
	expect(named(template)).toBe('Учебен план.xlsx');
	await page.getByTestId('school-file').setInputFiles({
		name: 'СУ Ботев.xlsx',
		mimeType: 'application/octet-stream',
		buffer: readFileSync(await template.path())
	});
	await expect(page).toHaveURL(/\/schools\/[0-9a-f-]+$/);
	const plan = await saved(page, 'export-excel');
	expect(named(plan)).toBe('СУ Ботев.xlsx');
	expect((await sheets(plan))[0].rows.map((r) => r.fields)).toEqual(
		(await sheets(template))[0].rows.map((r) => r.fields)
	);

	// A file that is no workbook says what to do instead.
	await page.goto(`${url}/schools`);
	await page.getByTestId('school-file').setInputFiles({
		name: 'план.xlsx',
		mimeType: 'application/octet-stream',
		buffer: Buffer.from('PK не е книга')
	});
	await expect(page.getByTestId('import-errors')).toContainText('запазете го наново');
	await deleteNetwork(page, url);
});

test('the poster is one upright A4 page with the join link', async ({ page, browserName }) => {
	const { url, link } = await createNetwork(page, 'Кабинет 12');
	await page.getByRole('link', { name: 'Плакат за вратата' }).click();
	const poster = page.getByTestId('poster');
	await expect(poster.getByText('Кабинет 12')).toBeVisible();
	await expect(poster.getByTestId('poster-qr')).toHaveAttribute('data-url', link);

	// On paper there is nothing else.
	await page.emulateMedia({ media: 'print' });
	await expect(page.locator('.print-root .poster')).toBeVisible();
	await expect(page.getByTestId('print-poster')).toBeHidden();
	if (browserName === 'chromium') {
		const pdf = (await page.pdf({ preferCSSPageSize: true })).toString('latin1');
		expect(pdf.match(/\/Type\s*\/Page\b/g)?.length).toBe(1);
		const [, width, height] = /\/MediaBox\s*\[\s*0 0 ([\d.]+) ([\d.]+)/.exec(pdf)!;
		expect([Math.round(Number(width)), Math.round(Number(height))]).toEqual([595, 842]);
	}
	await page.emulateMedia({ media: null });
	await deleteNetwork(page, url);
});

// Spec 0051: a room's computers appear by name as they are installed, and what is wrong
// with one is said in words.
test('a computer room fills up on its page', async ({ page, browserName }) => {
	const { url, link } = await createNetwork(page, 'Кабинет 14');
	const code = link.split('/').pop()!;
	const say = (id: string, name: string, resting: boolean) =>
		page.evaluate(
			([id, name, resting, code]) =>
				new Promise<void>((done, fail) => {
					const ws = new WebSocket(`ws://${location.host}/ws/worker`);
					ws.onopen = () =>
						ws.send(
							JSON.stringify({
								type: 'hello',
								protocol_version: 1,
								client_version: 'swarm-agent-0.1.2',
								client_id: id,
								join_code: code,
								device_name: name,
								resting,
								device: { backend: 'native', vendor: 'cpu', architecture: 'x86_64' }
							})
						);
					ws.onmessage = (e) => {
						const type = JSON.parse(e.data).type;
						if (type === 'welcome') done();
						if (type === 'error') fail(new Error(e.data));
						if (!resting) ws.close();
					};
				}),
			[id, name, resting, code] as const
		);

	await page.getByTestId('to-room').click();
	const computers = page.getByTestId('room-computer');
	await expect(page.getByTestId('room-count')).toContainText('Първият компютър ще се появи');
	// This server has no release with the installer.
	await expect(page.getByTestId('no-installer')).toBeVisible();

	await page.getByTestId('room-expected').fill('3');
	await page.getByTestId('room-expected').blur();
	await say(crypto.randomUUID(), 'LAB-02', true);
	await say(crypto.randomUUID(), 'LAB-10', false);
	await expect(page.getByTestId('room-count')).toContainText('2 от 3');
	await expect(page.getByTestId('room-count')).toContainText('1 има нужда от вас');
	await expect(computers.nth(0)).toContainText('LAB-10');
	await expect(computers.nth(0)).toHaveAttribute('data-state', 'gone');
	await expect(computers.nth(1)).toContainText('LAB-02');
	await expect(computers.nth(1)).toHaveAttribute('data-state', 'resting');
	await page.reload();
	await expect(page.getByTestId('room-count')).toContainText('2 от 3');

	// The administrator's sheet: one upright page, with this network's own commands.
	await page.getByRole('link', { name: 'Лист за администратора' }).click();
	await expect(page.getByTestId('admin-sheet')).toContainText(`Royak-${code}.msi`);
	await page.emulateMedia({ media: 'print' });
	await expect(page.locator('.print-root .paper')).toBeVisible();
	if (browserName === 'chromium') {
		const pdf = (await page.pdf({ preferCSSPageSize: true })).toString('latin1');
		expect(pdf.match(/\/Type\s*\/Page\b/g)?.length).toBe(1);
	}
	await page.emulateMedia({ media: null });
	await deleteNetwork(page, url);
});
