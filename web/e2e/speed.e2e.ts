import { expect, test, type Page } from '@playwright/test';
import { createNetwork, deleteNetwork } from './submit.ts';

// Spec 0068: every page is usable within two seconds on a mid-range phone, and does not grow
// heavier unnoticed. The phone is this machine's Chromium with its processor slowed down and
// a 4G connection; its weight is what crosses the network, compressed.
const MBIT = 9;
const ROUND_TRIP_MS = 85;
// GitHub's runners are themselves about half as fast as the laptop the budget was set on.
const SLOWER = process.env.CI ? 2 : 4;
const USABLE_MS = 2_000;

/** What each page may load, in KB: scripts, styles and fonts together. */
const BUDGET: [name: string, kb: number][] = [
	['/', 350],
	['/worker', 250],
	['/guide', 260],
	['/dashboard', 240],
	['/login', 240],
	['/verify', 240],
	['/app', 240],
	['', 260],
	['/start/texts', 260],
	['/jobs', 260],
	['/schools', 260],
	['/devices', 240]
];

declare global {
	interface Window {
		seen: { shown: number; busyUntil: number; moved: number };
	}
}

async function open(from: Page, address: string) {
	const context = await from
		.context()
		.browser()!
		.newContext({
			storageState: await from.context().storageState(),
			viewport: { width: 390, height: 844 },
			deviceScaleFactor: 2,
			isMobile: true
		});
	const page = await context.newPage();
	const phone = await context.newCDPSession(page);
	await phone.send('Network.enable');
	await phone.send('Network.emulateNetworkConditions', {
		offline: false,
		latency: ROUND_TRIP_MS,
		downloadThroughput: (MBIT * 1e6) / 8,
		uploadThroughput: 1e6 / 8
	});
	await phone.send('Emulation.setCPUThrottlingRate', { rate: SLOWER });
	const kinds = new Map<string, string>();
	let bytes = 0;
	phone.on('Network.responseReceived', (e) => kinds.set(e.requestId, e.type));
	phone.on('Network.loadingFinished', (e) => {
		if (['Script', 'Stylesheet', 'Font'].includes(kinds.get(e.requestId) ?? '')) {
			bytes += e.encodedDataLength;
		}
	});
	await page.addInitScript(() => {
		window.seen = { shown: 0, busyUntil: 0, moved: 0 };
		const watch = (type: string, each: (e: PerformanceEntry) => void) =>
			new PerformanceObserver((l) => l.getEntries().forEach(each)).observe({
				type,
				buffered: true
			});
		watch('largest-contentful-paint', (e) => (window.seen.shown = e.startTime));
		watch('longtask', (e) => (window.seen.busyUntil = e.startTime + e.duration));
		watch('layout-shift', (e) => (window.seen.moved += (e as unknown as { value: number }).value));
	});
	await page.goto(address, { waitUntil: 'load' });
	await page.waitForTimeout(1_500);
	const seen = await page.evaluate(() => window.seen);
	await context.close();
	return { ms: Math.max(seen.shown, seen.busyUntil), kb: bytes / 1024, moved: seen.moved };
}

test('every page is usable in two seconds on a mid-range phone', async ({ page }, info) => {
	test.skip(info.project.name !== 'cpu', 'measured in Chromium alone');
	test.setTimeout(180_000);
	const { url } = await createNetwork(page, 'Бързина');
	const wrong: string[] = [];
	for (const [name, budget] of BUDGET) {
		const inNetwork = !name || ['/start/texts', '/jobs', '/schools', '/devices'].includes(name);
		const address = inNetwork ? url + name : name;
		let got = await open(page, address);
		// A busy machine is slow once; a slow page is slow every time.
		if (got.ms > USABLE_MS) {
			const again = await open(page, address);
			if (again.ms < got.ms) got = again;
		}
		const label = inNetwork ? `network${name}` : name;
		console.log(
			`${label.padEnd(22)} ${Math.round(got.ms)} ms, ${Math.round(got.kb)} KB, moved ${got.moved.toFixed(3)}`
		);
		if (got.ms > USABLE_MS) wrong.push(`${label}: usable after ${Math.round(got.ms)} ms`);
		if (got.kb > budget) wrong.push(`${label}: ${Math.round(got.kb)} KB of ${budget}`);
		if (got.moved > 0.1) wrong.push(`${label}: its content moves (${got.moved.toFixed(2)})`);
	}
	expect(wrong).toEqual([]);
	await deleteNetwork(page, url);
});
