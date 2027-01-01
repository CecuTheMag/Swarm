// Browser devices for the soak test (spec 0026): headless Chromium tabs on the worker page,
// computing for as long as the script runs.
//
//   [GPU=1] node scripts/soak-browsers.mjs URL [TABS]     e.g. http://127.0.0.1:7711/worker 2
//
// Uses web's Playwright (`pnpm --dir web exec playwright install chromium` once).
// CHROMIUM names another Chromium to use, such as the system's.
// Each tab is a device of its own and computes on its CPU threads (`?backend=wasm`: headless
// Chromium has no WebGPU). With GPU=1 each is a window on this desktop that uses the graphics
// card. They keep computing while hidden (`?background`). The battery reading is stubbed, as
// in the browser tests, so a laptop on battery does not pause them. A tab that stops
// (the page crashed, the network dropped) is reopened.
import { createRequire } from 'node:module';

// web's Playwright, wherever this is run from.
const { chromium } = createRequire(new URL('../web/package.json', import.meta.url))(
	'@playwright/test'
);

const [url, tabs = '2'] = process.argv.slice(2);
if (!url) {
	console.error('usage: node scripts/soak-browsers.mjs URL [TABS]');
	process.exit(1);
}
const target = new URL(url);
const gpu = process.env.GPU === '1';
if (!gpu) target.searchParams.set('backend', 'wasm');
target.searchParams.set('background', '');

const browser = await chromium.launch({
	executablePath: process.env.CHROMIUM,
	...(gpu && {
		headless: false,
		args: [
			'--enable-unsafe-webgpu',
			'--enable-features=Vulkan',
			'--ignore-gpu-blocklist',
			// soak-front's certificate comes from the test's own authority; the page's workers
			// do not take Playwright's ignoreHTTPSErrors.
			'--ignore-certificate-errors',
			...(process.env.WAYLAND_DISPLAY ? ['--ozone-platform=wayland'] : [])
		]
	})
});

const pluggedIn = () => {
	// Plugged in and full: the worker never pauses for the battery.
	Object.defineProperty(navigator, 'getBattery', {
		value: async () => ({
			charging: true,
			level: 1,
			addEventListener() {},
			removeEventListener() {}
		})
	});
};

let closing = false;

async function tab(i) {
	// A context of its own: another device to the coordinator.
	const context = await browser.newContext();
	await context.addInitScript(pluggedIn);
	while (!closing) {
		const page = await context.newPage().catch(() => null);
		if (!page) return;
		try {
			await page.goto(target.href);
			await page.getByRole('button', { name: 'Включи се' }).click();
			console.log(`${new Date().toISOString()} tab ${i}: joined`);
			// Until the page goes away.
			await new Promise((resolve) => {
				page.on('close', resolve);
				page.on('crash', resolve);
			});
		} catch (e) {
			console.log(`${new Date().toISOString()} tab ${i}: ${e.message.split('\n')[0]}`);
		}
		await page.close().catch(() => {});
		await new Promise((r) => setTimeout(r, 10_000));
	}
}

for (const signal of ['SIGINT', 'SIGTERM']) {
	process.on(signal, async () => {
		closing = true;
		await browser.close().catch(() => {});
		process.exit(0);
	});
}
await Promise.all(Array.from({ length: Number(tabs) }, (_, i) => tab(i)));
