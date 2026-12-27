// Spec 0065: the page with a network's keys gives the clients, and a first job to copy. What
// the clients do is tested in crates/coordinator/tests/clients.rs.

import { expect, test } from '@playwright/test';
import { problems } from './a11y.ts';
import { createNetwork, deleteNetwork } from './submit.ts';

test('a developer finds the clients and a first job with this address', async ({ page }) => {
	const { url } = await createNetwork(page, 'Програмисти');
	await page.goto(`${url}/api`);
	const origin = new URL(page.url()).origin;
	const job = page.getByTestId('first-job');
	await expect(job).toContainText(`Swarm("${origin}", "swk_…")`);
	for (const [way, file, says] of [
		['python', 'swarm.py', 'from swarm import Swarm'],
		['javascript', 'swarm-client.js', 'await job.wait()'],
		['command', 'swarm.py', `python3 swarm.py login ${origin}`]
	]) {
		await page.getByTestId(`way-${way}`).check({ force: true });
		await expect(job).toContainText(says);
		await expect(page.getByRole('link', { name: file, exact: true })).toBeVisible();
		const response = await page.request.get(`/clients/${file}`);
		expect(response.status()).toBe(200);
		expect(await response.text()).toContain('class Swarm');
	}
	await page.getByTestId('way-command').focus();
	await page.keyboard.press('ArrowRight');
	await expect(job).toContainText('curl -X POST');
	expect((await page.request.get('/clients/swarm.h')).status()).toBe(200);
	expect(await problems(page)).toEqual([]);
	await page.setViewportSize({ width: 320, height: 640 });
	expect(
		await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
	).toBeLessThanOrEqual(0);
	await deleteNetwork(page, url);
});
