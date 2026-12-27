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
