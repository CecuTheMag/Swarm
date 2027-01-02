import { expect, test } from '@playwright/test';
import { createNetwork, deleteNetwork } from './submit.ts';
import type { JobSummary } from '../src/lib/protocol/JobSummary.ts';

// A graphics driver that restarts, or a computer whose memory runs out, takes the GPU from
// the page. The device computes on it again by itself: nobody has to reload the page.

test('a device whose GPU is lost computes on it again by itself', async ({
	page,
	browser,
	baseURL
}, info) => {
	test.skip(info.project.name !== 'webgpu', 'needs a GPU to lose');
	test.setTimeout(120_000);
	const { url, link } = await createNetwork(page, 'Зала с видеокарта');
	const api = `/api/networks/${new URL(url).pathname.split('/').at(-1)}/jobs`;
	const compute = async (seed: number) => {
		const res = await page.request.post(api, {
			headers: { origin: baseURL! },
			data: {
				template: 'pi',
				params: { units: 8, samples_per_unit: 65536, seed },
				quorum: 1
			}
		});
		expect(res.status()).toBe(201);
		const { id } = (await res.json()) as JobSummary;
		await expect
			.poll(
				async () => ((await (await page.request.get(`${api}/${id}`)).json()) as JobSummary).status,
				{ timeout: 60_000 }
			)
			.toBe('done');
	};

	const own = await browser.newContext({ baseURL });
	const device = await own.newPage();
	await device.goto(link);
	await device.getByRole('button', { name: 'Включи се' }).click();
	await compute(1);
	await expect(device.getByTestId('device')).toHaveAttribute('data-backend', 'webgpu');

	const cdp = await browser.newBrowserCDPSession();
	// Chromium ends the process that holds the GPU; the command itself gets no answer.
	void cdp.send('Browser.crashGpuProcess').catch(() => {});
	const status = device.getByTestId('status');
	await expect(status).toHaveAttribute('data-status', 'recovering', { timeout: 15_000 });
	await expect(status).toHaveText('Графичният процесор спря да отговаря');
	await expect(status).toHaveAttribute('data-status', /waiting|computing/, { timeout: 30_000 });
	await expect(device.getByTestId('device')).toHaveAttribute('data-backend', 'webgpu');
	await compute(2);
	await own.close();
	await deleteNetwork(page, url);
});
