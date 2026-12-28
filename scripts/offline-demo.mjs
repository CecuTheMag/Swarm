// The demo without internet, rehearsed (spec 0070): the stack of `just stack` on this machine,
// a presenter's browser and three devices, none of which can look up any address but this
// machine's. Things are broken on purpose while a picture is drawn, and it has to finish.
//
//   just offline-demo          (runs it twice; the stack has to be up: `just stack`)
//
// OFFLINE_EMAIL and OFFLINE_PASSWORD are the account to present with. Says what each step
// took, and exits with 1 at the first thing that does not work.
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';

const { chromium, expect } = createRequire(new URL('../web/package.json', import.meta.url))(
	'@playwright/test'
);
const SITE = 'http://localhost:7781';
const { OFFLINE_EMAIL: email, OFFLINE_PASSWORD: password } = process.env;
if (!email || !password) throw new Error('OFFLINE_EMAIL and OFFLINE_PASSWORD are not set');

const outside = new Set();
const started = Date.now();
let last = started;
const step = (what) => {
	const now = Date.now();
	console.log(`${((now - last) / 1000).toFixed(1).padStart(6)} s  ${what}`);
	last = now;
};
/** Kills a part of the server the hard way and starts it again. */
const crash = (service) =>
	execFileSync('docker', ['restart', '-s', 'KILL', '-t', '0', `swarm-stack-${service}-1`], {
		stdio: 'ignore'
	});

const browser = await chromium.launch({
	args: [
		'--enable-unsafe-webgpu',
		'--enable-features=Vulkan',
		// As with the Wi-Fi off: no name but this machine's has an address.
		'--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE localhost , EXCLUDE 127.0.0.1'
	]
});
const visitor = async () => {
	const context = await browser.newContext({ viewport: { width: 1600, height: 900 } });
	// A laptop on battery would pause its devices; the presenter plugs it in.
	await context.addInitScript(() =>
		Object.defineProperty(navigator, 'getBattery', {
			value: async () => ({
				charging: true,
				level: 1,
				addEventListener() {},
				removeEventListener() {}
			})
		})
	);
	context.on('request', (r) => {
		const { protocol, hostname, origin } = new URL(r.url());
		if (/^(https?|wss?):$/.test(protocol) && hostname !== 'localhost') outside.add(origin);
	});
	return context.newPage();
};

try {
	const page = await visitor();
	await page.goto(`${SITE}/login`);
	await page.getByTestId('login-email').fill(email);
	await page.getByTestId('login-password').fill(password);
	await page.getByRole('button', { name: 'Влез' }).click();
	await page.waitForURL(/\/app$/, { timeout: 15_000 }).catch(async () => {
		throw new Error(
			`no console after signing in: ${(await page.locator('main').innerText()).slice(0, 400)}`
		);
	});
	await page.getByTestId('new-network-name').fill('Защита без интернет');
	await page.getByRole('button', { name: 'Създай' }).click();
	const link = await page.getByTestId('join-link').inputValue({ timeout: 30_000 });
	const network = page.url();
	const api = `${SITE}/api/networks/${new URL(network).pathname.split('/').at(-1)}/jobs`;
	step('signed in, a network with its link');

	const devices = [];
	for (let i = 0; i < 3; i++) {
		const device = await visitor();
		await device.goto(`${link}?background`);
		await device.getByRole('button', { name: 'Включи се' }).click();
		devices.push(device);
	}
	const working = (device) =>
		expect(device.getByTestId('status')).toHaveAttribute('data-status', /computing|waiting/, {
			timeout: 60_000
		});
	for (const device of devices) await working(device);
	step('three devices joined');

	const res = await page.request.post(api, {
		headers: { origin: SITE },
		data: {
			template: 'pt',
			params: { width: 960, height: 540, tile: 64, spp: 64, passes: 8, seed: 42 }
		}
	});
	expect(res.status()).toBe(201);
	const { id } = await res.json();
	const job = async () => (await page.request.get(`${api}/${id}`)).json();
	/** The share that is done; nothing while the server is away. */
	const share = () =>
		job().then(
			(j) => j.units_done / j.units_total,
			() => undefined
		);
	const goesOn = async () => {
		await expect.poll(share, { timeout: 60_000 }).toEqual(expect.any(Number));
		const from = await share();
		if (from < 1) await expect.poll(share, { timeout: 90_000 }).toBeGreaterThan(from);
	};
	await page.goto(`${network}/live?job=${id}`);
	await expect(page.getByTestId('render-devices')).toHaveText('3', { timeout: 30_000 });
	await expect.poll(share, { timeout: 90_000 }).toBeGreaterThan(0.1);
	step('the picture is being drawn, the live view shows it');

	await page.getByTestId('chaos-kill').click();
	await expect(page.getByTestId('chaos-message')).toContainText('Изключено');
	await goesOn();
	step('a device switched off from the panel; the work went on');

	for (const service of ['coordinator', 'postgres', 'proxy']) {
		crash(service);
		await goesOn();
		for (const device of devices) await working(device);
		step(
			`${service} crashed at ${Math.round(100 * (await share()))} %; back, and the work went on`
		);
	}
	// Never reloaded: it can only know this if it follows the work again.
	await expect(page.getByTestId('render-status')).toHaveAttribute('data-status', 'done', {
		timeout: 300_000
	});
	expect((await job()).status).toBe('done');
	await expect(page.getByTestId('render-devices')).toHaveText('3');
	step('the picture is whole; the live view, never reloaded, says so, with three devices');

	for (const device of devices) await device.context().close();
	await page.goto(`${network}/rules`);
	await page.getByTestId('delete-network').click();
	await page.getByTestId('delete-network').click();
	await page.waitForURL(/\/app$/);
	expect([...outside]).toEqual([]);
	console.log(
		`PASS in ${Math.round((Date.now() - started) / 1000)} s; nothing was asked of any other machine`
	);
} finally {
	await browser.close();
}
