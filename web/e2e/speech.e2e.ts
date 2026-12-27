import { expect, test } from '@playwright/test';
import { problems } from './a11y.ts';
import { createNetwork, deleteNetwork } from './submit.ts';

// Spec 0036 in the browser: a recording opened, cut and uploaded by the console, and
// transcribed by a device with the catalog's tiny test model (random weights: what it
// hears means nothing).

/** A WAV file of `seconds` of a tone, silent for the half second at `pause`. */
function wav(seconds: number, pause: number): Buffer {
	const rate = 16_000;
	const samples = Buffer.alloc(seconds * rate * 2);
	for (let i = 0; i < seconds * rate; i++) {
		const quiet = i > pause * rate && i < (pause + 0.5) * rate;
		samples.writeInt16LE(quiet ? 0 : Math.round(8000 * Math.sin(i / 7)), i * 2);
	}
	const head = Buffer.alloc(44);
	head.write('RIFF', 0);
	head.writeUInt32LE(36 + samples.length, 4);
	head.write('WAVEfmt ', 8);
	head.writeUInt32LE(16, 16);
	head.writeUInt16LE(1, 20);
	head.writeUInt16LE(1, 22);
	head.writeUInt32LE(rate, 24);
	head.writeUInt32LE(rate * 2, 28);
	head.writeUInt16LE(2, 32);
	head.writeUInt16LE(16, 34);
	head.write('data', 36);
	head.writeUInt32LE(samples.length, 40);
	return Buffer.concat([head, samples]);
}

test('a recording becomes a transcript with times', async ({ page, browser }, testInfo) => {
	// The test model never ends its answer: three times 444 tokens, one by one, which take
	// SwiftShader minutes (over three on CI) and a CPU seconds. Speech on real GPUs is
	// measured in docs/measurements.md.
	test.skip(testInfo.project.name === 'webgpu', 'too slow on a GPU emulated in software');
	test.setTimeout(240_000);
	await createNetwork(page, 'Записи');
	const networkUrl = page.url();
	const link = await page.getByTestId('join-link').inputValue();
	const context = await browser.newContext();
	const device = await context.newPage();
	await device.goto(link);
	await device.getByRole('button', { name: 'Включи се' }).click();
	await expect(device.getByTestId('status')).toHaveAttribute('data-status', /waiting|computing/, {
		timeout: 30_000
	});

	await page.goto(`${networkUrl}/jobs?test-models`);
	await page.getByTestId('kind-asr').click();
	await page
		.getByTestId('asr-model')
		.selectOption('Xenova/tiny-random-WhisperForConditionalGeneration');
	await page.getByTestId('asr-quorum').selectOption('1');
	await page
		.getByTestId('asr-file')
		.setInputFiles({ name: 'урок.wav', mimeType: 'audio/wav', buffer: wav(40, 22) });
	await page.getByTestId('asr-terms').fill('Менделеев, валентност');
	await page.getByTestId('agreed').check();
	await page.getByTestId('start-job').click();
	await page.getByTestId('transcript-link').first().click();

	await expect(page.getByTestId('transcript')).toHaveAttribute('data-status', 'done', {
		timeout: 180_000
	});
	// Cut in the pause: a piece up to it and one after it.
	const said = page.locator('[data-testid=said][data-heard=true]');
	await expect(said).toHaveCount(2);
	await expect(said.nth(1)).toContainText('0:22');

	// Corrected part by part (spec 0060), with the sound this tab sent still at hand.
	const correct = page.getByTestId('correct');
	const text = page.getByTestId('said-text');
	await expect(page.getByTestId('sound-ready')).toBeVisible();
	await correct.nth(0).click();
	await expect(text).toBeFocused();
	await text.fill('Днес говорим за Менделев.');
	await page.getByTestId('save-next').click();
	await expect(text).not.toHaveValue(/Днес/);
	await text.fill('Законът на Менделев е важен.');
	await page.getByTestId('save-said').click();
	await expect(correct.nth(1)).toHaveText('Законът на Менделев е важен.');
	await expect(said.nth(0)).toContainText('поправено');
	// A name put right once is offered everywhere.
	await correct.nth(0).click();
	await text.fill('Днес говорим за Менделеев.');
	await page.getByTestId('save-said').click();
	await expect(page.getByTestId('again')).toContainText('на още 1 място');
	await page.getByTestId('everywhere').click();
	await expect(correct.nth(1)).toHaveText('Законът на Менделеев е важен.');

	await expect(page.getByTestId('corrected')).toContainText('в 2 от 2 части');

	// After a reload the text is there and the sound is not: only the same file gives it.
	await page.reload();
	await expect(correct.nth(0)).toHaveText('Днес говорим за Менделеев.');
	await expect(page.getByTestId('listen')).toHaveCount(0);
	const pick = page.getByTestId('same-recording');
	await pick.setInputFiles({ name: 'друг.wav', mimeType: 'audio/wav', buffer: wav(30, 20) });
	await expect(page.getByRole('alert')).toContainText('друг запис');
	await pick.setInputFiles({ name: 'урок.wav', mimeType: 'audio/wav', buffer: wav(40, 22) });
	await page.getByTestId('listen').nth(1).click();
	await expect(page.getByRole('button', { name: 'Спри частта от 0:22' })).toBeVisible();

	// A colleague was quicker: nobody's text is lost.
	await correct.nth(1).click();
	await text.fill('Моят текст.');
	const other = await page.context().newPage();
	await other.goto(page.url());
	await other.getByTestId('correct').nth(1).click();
	await other.getByTestId('said-text').fill('Текст на колега.');
	await other.getByTestId('save-said').click();
	await expect(other.getByTestId('correct').nth(1)).toHaveText('Текст на колега.');
	await other.close();
	await page.getByTestId('save-said').click();
	await expect(page.getByRole('alert')).toContainText('Друг човек промени');
	await expect(page.getByTestId('theirs')).toHaveText('Текст на колега.');
	await expect(text).toHaveValue('Моят текст.');
	// From the top: what is scrolled under the menu bar counts as covered.
	await page.evaluate(() => window.scrollTo(0, 0));
	expect(await problems(page)).toEqual([]);
	await page.getByRole('button', { name: 'Откажи' }).click();

	const download = page.waitForEvent('download');
	await page.getByTestId('download-text').click();
	expect((await download).suggestedFilename()).toBe('урок.txt');
	const saved = await (await download).createReadStream();
	expect((await saved.toArray()).join('')).toBe('Днес говорим за Менделеев.\nТекст на колега.\n');
	const word = page.waitForEvent('download');
	await page.getByTestId('download-word').click();
	expect((await word).suggestedFilename()).toBe('урок.docx');

	// The summary starts from the corrected text, seen first.
	await page.getByTestId('summarise').click();
	await expect(page.getByTestId('texts')).toHaveValue(/Днес говорим за Менделеев/);

	await context.close();
	await deleteNetwork(page, networkUrl);
});
