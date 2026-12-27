import { expect, test, type Page } from '@playwright/test';
import { SUBMIT_HEADERS, SUBMIT_PASSWORD, createNetwork, deleteNetwork } from './submit.ts';
import type { JobSummary } from '../src/lib/protocol/JobSummary.ts';

// The chaos panel (spec 0008) on the projector page, against the real coordinator.

test.use({ viewport: { width: 1920, height: 1080 } });

// Small tiles that take the CPU a moment, so the job runs while the panel is used.
const render = (passes: number, seed: number) => ({
	template: 'pt',
	params: { width: 320, height: 180, tile: 32, spp: 64, passes, seed }
});

/** Switches the only device off; it comes back as a new one. */
async function switchOff(page: Page, worker: Page) {
	await expect(page.getByTestId('render-devices')).toHaveText('1');
	await page.getByTestId('chaos-kill').click();
	await expect(page.getByTestId('chaos-message')).toContainText('Изключено');
	await expect(page.getByTestId('feed')).toContainText('Изключи се');
	await expect(page.getByTestId('chaos-totals')).toContainText('Изключили се: 1');
	await expect(worker.getByTestId('status')).toHaveAttribute('data-status', /computing|waiting/, {
		timeout: 20_000
	});
	await expect(page.getByTestId('render-devices')).toHaveText('1');
}

test('the organiser switches a device off, with the password', async ({
	page,
	context,
	request
}) => {
	test.setTimeout(120_000);
	const worker = await context.newPage();
	await worker.goto('/worker');
	await worker.getByRole('button', { name: 'Включи се' }).click();
	const res = await request.post('/api/jobs', { headers: SUBMIT_HEADERS, data: render(64, 99) });
	expect(res.status()).toBe(201);
	const { id } = (await res.json()) as JobSummary;
	try {
		// Without the password the room's view has no controls.
		await page.goto(`/render/${id}`);
		await expect(page.getByTestId('render-devices')).toHaveText('1');
		await expect(page.getByTestId('chaos-panel')).toHaveCount(0);

		await page.evaluate(
			(pw) => sessionStorage.setItem('swarm-submit-password', pw),
			SUBMIT_PASSWORD
		);
		await page.reload();
		await expect(page.getByTestId('chaos-panel')).toBeVisible();
		await switchOff(page, worker);
	} finally {
		await request.post(`/api/jobs/${id}/cancel`, { headers: SUBMIT_HEADERS });
		await worker.getByRole('button', { name: 'Спри' }).click();
	}
	// Nothing is left connected for the next test to count.
	await expect(page.getByTestId('render-devices')).toHaveText('0', { timeout: 20_000 });
});

test('a cheater added to a network is caught, and the honest device is not', async ({
	page,
	browser,
	baseURL
}) => {
	test.setTimeout(300_000);
	const { url, link } = await createNetwork(page, 'Зала с измамник');
	const api = `/api/networks/${new URL(url).pathname.split('/').at(-1)}/jobs`;
	const job = async (data: object) => {
		const res = await page.request.post(api, { headers: { origin: baseURL! }, data });
		expect(res.status()).toBe(201);
		return (await res.json()) as JobSummary;
	};
	const status = async (id: string) =>
		((await (await page.request.get(`${api}/${id}`)).json()) as JobSummary).status;
	const device = async () => {
		const own = await browser.newContext({ baseURL });
		const at = await own.newPage();
		await at.goto(link);
		await at.getByRole('button', { name: 'Включи се' }).click();
		return at;
	};

	// Known answers are what two devices agreed on; then one of them leaves.
	const [worker, second] = [await device(), await device()];
	const known = await job({
		template: 'pi',
		params: { units: 8, samples_per_unit: 65536, seed: 4242 },
		quorum: 2
	});
	await expect.poll(() => status(known.id), { timeout: 60_000 }).toBe('done');
	await second.context().close();

	// Nobody checks the results of these jobs, so the cheater's are accepted until a
	// known answer gives it away. The second is work for afterwards: a fast computer
	// finishes the first in seconds, and a cheater is caught only by the work it is given.
	const first = await job({ ...render(4, 99), quorum: 1 });
	await job({ ...render(64, 100), quorum: 1 });
	await page.goto(`${url}/live?job=${first.id}`);
	await expect(page.getByTestId('render-devices')).toHaveText('1', { timeout: 20_000 });
	await switchOff(page, worker);

	await page.getByTestId('chaos-cheater').click();
	await expect(page.getByTestId('chaos-message')).toContainText('Измамник се включва');
	await expect(page.getByTestId('caught-count')).toHaveText('1', { timeout: 120_000 });
	await expect(page.getByTestId('feed')).toContainText('Хванат измамник');
	// One device renders 256 tiles in software: on a slow CI runner 223 were done
	// after a minute (run 42278907355).
	await expect.poll(() => status(first.id), { timeout: 120_000 }).toBe('done');
	await expect(page.getByTestId('caught-count')).toHaveText('1');
	await expect(worker.getByTestId('status')).toHaveAttribute('data-status', /computing|waiting/);
	await worker.context().close();
	await deleteNetwork(page, url);
});
