import { expect, test } from '@playwright/test';

const WINDOWS = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/140 Safari/537.36';
const ANDROID = 'Mozilla/5.0 (Linux; Android 16) Chrome/140 Mobile Safari/537.36';

// The app is one press away, for the system the page is open on.
test('the download page offers the file for this system, and the network to join', async ({
	browser
}) => {
	const page = await browser.newPage({ userAgent: WINDOWS });
	await page.goto('/download?code=344tbkag7c');
	await expect(page.getByTestId('download-app')).toHaveAttribute('href', /-setup\.exe$/);
	await expect(page.getByTestId('download-join').locator('input')).toHaveValue(
		/\/join\/344tbkag7c$/
	);
	await page.getByRole('radio', { name: 'macOS' }).click();
	await expect(page.getByTestId('download-app')).toHaveAttribute('href', /\.dmg$/);
	await page.close();
});

test('a phone is told there is nothing to install', async ({ browser }) => {
	const page = await browser.newPage({ userAgent: ANDROID });
	await page.goto('/download');
	const card = page.getByTestId('download-phone');
	await expect(card).toBeVisible();
	await expect(card.getByRole('link', { name: 'Включи телефона' })).toHaveAttribute(
		'href',
		'/worker'
	);
	await page.close();
});
