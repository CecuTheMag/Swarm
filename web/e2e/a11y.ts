// The automatic part of WCAG 2.2 AA (spec 0048), for the page a test has open.

import { AxeBuilder } from '@axe-core/playwright';
import { expect, type Page } from '@playwright/test';

const WCAG = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'];

/** What is wrong with the page as it stands. */
export const problems = async (page: Page) =>
	(
		await new AxeBuilder({ page })
			// Beside the rules of WCAG, a screen reader can jump to the content of every page.
			.options({ runOnly: WCAG, rules: { 'landmark-one-main': { enabled: true } } })
			// The rows of the API's reference are drawn by Swagger UI, for programmers: a button
			// with a link inside. Everything in them can still be reached with the keyboard.
			.exclude('.opblock-summary')
			.analyze()
	).violations.flatMap((v) =>
		v.nodes.map((n) => `${v.id}: ${n.target.join(' ')} ${n.any[0]?.message ?? v.help}`)
	);

/** What is wrong with the page at `path`, in both themes and at both widths. */
export async function check(page: Page, path: string): Promise<string[]> {
	const found = new Set<string>();
	for (const [colorScheme, width] of [
		['light', 1280],
		['dark', 390]
	] as const) {
		await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' });
		await page.setViewportSize({ width, height: 850 });
		await page.goto(path);
		await expect(page.locator('h1, h2').first()).toBeVisible();
		// Until its data is there; a page that keeps asking the server is never idle.
		await page.waitForLoadState('networkidle', { timeout: 2_000 }).catch(() => {});
		await page.addStyleTag({ content: '*{transition:none!important;animation:none!important}' });
		for (const p of await problems(page)) found.add(`${colorScheme} ${width}: ${p}`);
		const wide = await page.evaluate(() => document.documentElement.scrollWidth);
		if (wide > width) found.add(`${width}: the page scrolls sideways, it is ${wide} px wide`);
	}
	return [...found];
}
