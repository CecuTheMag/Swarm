import { expect, test } from '@playwright/test';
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
	const download = page.waitForEvent('download');
	await page.getByTestId('download-text').click();
	expect((await download).suggestedFilename()).toBe('урок.txt');
	const word = page.waitForEvent('download');
	await page.getByTestId('download-word').click();
	expect((await word).suggestedFilename()).toBe('урок.docx');

	await context.close();
	await deleteNetwork(page, networkUrl);
});
